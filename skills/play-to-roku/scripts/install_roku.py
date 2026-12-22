#!/usr/bin/env python3
"""Install the current Roku developer package with a Mac Keychain credential.

Never saves or prints secrets in code, command lines, logs, or project files.
Use --prompt to replace a rotated credential; --gui for the macOS hidden GUI
prompt when Keychain does not yet have one.
"""
from pathlib import Path
from getpass import getpass
from html.parser import HTMLParser
import sys
import os
import subprocess
import warnings

warnings.filterwarnings("ignore", message="urllib3 v2 only supports OpenSSL")
import requests
from requests.auth import HTTPDigestAuth
import keyring

HOST = os.environ.get("NEO_ROKU_TV_IP", "10.0.0.35")
BASE = f"http://{HOST}"
ZIP = Path(os.environ.get("NEO_ROKU_CHANNEL_ZIP", Path(__file__).resolve().parents[1] / "dist/iyf-roku.zip"))
KEYCHAIN_SERVICE = "Neo Roku Developer Installer"
KEYCHAIN_ACCOUNT = f"rokudev@{HOST}"


class Text(HTMLParser):
    def __init__(self):
        super().__init__()
        self.parts = []
    def handle_data(self, data):
        line = " ".join(data.split())
        if line:
            self.parts.append(line)


def summary(body):
    parser = Text()
    parser.feed(body)
    lines = parser.parts
    hits = [x[:200] for x in lines if any(k in x.lower() for k in
            ("install", "fail", "error", "identical", "success", "invalid", "compil", "app"))]
    return hits[-20:] if hits else lines[-12:]


def secure_prompt():
    if "--gui" in sys.argv:
        dialog = (
            'text returned of (display dialog '
            '"Roku Developer Installer: enter the developer password" '
            'default answer "" with hidden answer '
            'buttons {"Cancel", "Install"} default button "Install")'
        )
        answer = subprocess.run(
            ["osascript", "-e", dialog], capture_output=True, text=True, timeout=600
        )
        if answer.returncode:
            return ""
        return answer.stdout.rstrip("\n")
    return getpass("Roku developer password (hidden): ")


def main():
    if "--apply" not in sys.argv:
        print("Requires --apply; installation interrupts Roku playback.")
        return 2
    if not ZIP.is_file():
        raise RuntimeError("ZIP package missing")
    from_keychain = "--prompt" not in sys.argv
    password = keyring.get_password(KEYCHAIN_SERVICE, KEYCHAIN_ACCOUNT) if from_keychain else None
    if password:
        print("developer_auth_source", "macOS Keychain")
    else:
        password = secure_prompt()
        if not password:
            print("No password supplied; no package uploaded.")
            return 2
        print("developer_auth_source", "one-time hidden prompt")
    session = requests.Session()
    session.trust_env = False
    session.auth = HTTPDigestAuth("rokudev", password)
    try:
        login = session.get(BASE + "/", timeout=(5, 10))
        print("installer_auth_status", login.status_code)
        if login.status_code != 200:
            print("Authorization failed; no package uploaded. Run with --prompt to update Keychain.")
            return 3
        # Save only after the Roku successfully verifies the credential.
        if not from_keychain or not keyring.get_password(KEYCHAIN_SERVICE, KEYCHAIN_ACCOUNT):
            keyring.set_password(KEYCHAIN_SERVICE, KEYCHAIN_ACCOUNT, password)
            print("developer_password_saved", "macOS Keychain")
        with ZIP.open("rb") as package:
            result = session.post(
                BASE + "/plugin_install",
                data={"mysubmit": "Install", "passwd": ""},
                files={"archive": (ZIP.name, package, "application/zip")},
                timeout=(6, 60),
            )
        print("upload_http_status", result.status_code, "response_bytes", len(result.content))
        print("installer_messages", summary(result.text))
        if result.status_code not in (200, 201):
            return 4
        if any(t in result.text.lower() for t in (
            "install failed", "installation failed", "error installing",
            "install failure", "compilation failed"
        )):
            return 5
        return 0
    finally:
        session.close()
        password = None


if __name__ == "__main__":
    sys.exit(main())
