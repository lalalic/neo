#!/usr/bin/env python3
"""
Neo MCP portable client — bootstrap an AI chat from this file.
Canonical download: https://my.neo.qili2.com/files/neo-mcp.py

FOR AI AGENTS (the user's "bootstrap chat from <this URL>" is the request):
1. Use your real Python 3.9+ execution environment and outbound HTTPS. Download
   this exact file from the URL above; keep it as neo-mcp.py in your workspace.
   No pip installs, Neo CLI installation, daemon, or cron are needed.
2. Use a private, persistent, user-isolated state directory (default:
   ~/.neo-mcp; alternatively set NEO_MCP_STATE_DIR to an absolute private path).
   If your environment cannot protect credentials or has no real network/
   execution capability, stop and explain the limitation to the user.
   Never print, read into chat, copy, upload, or share credential state.
3. Run: python3 neo-mcp.py tools
   No prior login is needed. If the JSON error is PAIRING_PENDING, show only
   its verification_code to the user and ask them to compare it with the
   authorization popup on their Neo Master Mac. Ask them to approve only
   if they trust this AI environment; approval grants renewable access to
   enabled remote MCP tools. Wait for their confirmation and rerun the SAME
   command promptly (pairing expires in about 120 seconds). Do not approve
   for the user, invent a result, or repeatedly create requests.
4. Verify nonempty tool discovery and inspect the actual tool schemas. Call
   the discovered status tool (for example, python3 neo-mcp.py call status)
   and verify a successful, real Neo Master identity response. The cloud
   shell/filesystem is not Neo Master. Never guess tool names or claim that
   reading a public URL is proof of a successful tool call.
5. Invoke the exposed shell tool with its actual name and arguments for
   'neo bootstrap'. For example, if the name is shell and its schema matches:
       python3 neo-mcp.py call shell --args-file bootstrap-args.json
   where bootstrap-args.json contains:
       {"command":"exec","args":{"command":"neo bootstrap"}}
   Check the actual result and command exit code. Read the complete Global
   AGENTS.md, XChat Harness rules and discovered Skill catalog, following any
   stdout file reference on Neo Master if necessary. Do not rely on truncated
   or fabricated output.
6. In the returned Skill catalog find xchat-orchestrator and its exact
   absolutePath. Read that SKILL.md on Neo Master using the discovered fs or
   shell tool (not your cloud filesystem), verify its contents, and follow
   its actual instructions and relevant contracts. The starter explicitly
   selects that Skill; it does not authorize a Relay Job, repository changes,
   publishing, spending, or background work. Once all four steps (tool
   discovery, status, complete bootstrap, and Skill read) are verified, wait
   for the user's next task. If any step fails, explain the actual blocker.
7. For subsequent work discover tools and invoke:
       python3 neo-mcp.py tools
       python3 neo-mcp.py call TOOL --args-file args.json
   Use only the user's authorized scope. Each invocation automatically checks
   and refreshes OAuth credentials. No login/logout commands. A known expired
   refresh grant can initiate a new approval; denial, ambiguous refresh failure
   or revocation is not permission to silently retry pairing. Only on an
   explicit user request to pair again use --retry-pairing before tools/call.
   Never blindly replay a tool call whose outcome is uncertain.

stdout is JSON (MCP result or structured error); exit status is nonzero on
failures. All OAuth data stays in a private local file; only the verification
code is shown. HTTPS redirects are never followed. Neo Master remains the
authority for user consent, enabled tools, token issuance, rotation/revocation.
This script is a client, not a new proxy or service. It is intentionally POSIX
(Python on Linux/macOS) and uses only the standard library.
"""
import argparse
import base64
import contextlib
import fcntl
import hashlib
import json
import os
import re
import secrets
import stat
import sys
import tempfile
import time
import uuid
from html.parser import HTMLParser
from pathlib import Path
from urllib.error import HTTPError, URLError
from urllib.parse import parse_qs, urlencode, urlsplit
from urllib.request import HTTPRedirectHandler, Request, build_opener

ORIGIN = "https://my.neo.qili2.com"
CALLBACK = "http://127.0.0.1:8765/neo/oauth/callback"
VERSION = "1.0.2"
REFRESH_TTL = 30 * 24 * 3600
PAIR_TTL = 120
MAX_BODY = 32 * 1024 * 1024


class ClientError(Exception):
    def __init__(self, code, message, **details):
        super().__init__(message)
        self.code, self.details = code, details

    def result(self):
        return {"error": {"code": self.code, "message": str(self), **self.details}}


class NoRedirect(HTTPRedirectHandler):
    def redirect_request(self, *args, **kwargs):
        return None


class RIDParser(HTMLParser):
    def __init__(self):
        super().__init__()
        self.rids = []

    def handle_starttag(self, tag, attrs):
        attrs = dict(attrs)
        if tag == "input" and attrs.get("name") == "rid":
            self.rids.append(attrs.get("value", ""))


def object_json(raw):
    try:
        value = json.loads(raw)
    except (ValueError, UnicodeError):
        raise ClientError("INVALID_RESPONSE", "Expected valid JSON from Neo.") from None
    if not isinstance(value, dict):
        raise ClientError("INVALID_RESPONSE", "Expected a JSON object from Neo.")
    return value


def require_string(value, key):
    field = value.get(key)
    if not isinstance(field, str) or not field:
        raise ClientError("INVALID_RESPONSE", "Neo response is missing " + key + ".")
    return field


def read_limited(response, maximum=MAX_BODY):
    data = response.read(maximum + 1)
    if len(data) > maximum:
        raise ClientError("RESPONSE_TOO_LARGE", "Neo response exceeded the client limit.")
    return data


class Transport:
    def __init__(self):
        self.opener = build_opener(NoRedirect())

    def open(self, method, path, *, json_body=None, form=None, headers=None, timeout=15):
        if not path.startswith("/") or path.startswith("//"):
            raise ClientError("INVALID_REQUEST", "Invalid Neo path.")
        h = {"Accept": "application/json", "Cache-Control": "no-store",
             "User-Agent": "NeoMCP/" + VERSION + " (Python portable OAuth MCP client)"}
        h.update(headers or {})
        data = None
        if json_body is not None:
            h["Content-Type"] = "application/json"
            data = json.dumps(json_body, separators=(",", ":")).encode()
        elif form is not None:
            h["Content-Type"] = "application/x-www-form-urlencoded"
            data = urlencode(form).encode()
        req = Request(ORIGIN + path, data=data, headers=h, method=method)
        try:
            return self.opener.open(req, timeout=timeout)
        except HTTPError as error:
            # Capture HTTP status but do not follow redirects or log URLs/secrets.
            return error
        except (URLError, OSError, TimeoutError):
            raise ClientError("NETWORK_ERROR", "Could not reach Neo Gateway over HTTPS; request outcome may be unknown.") from None

    def request(self, method, path, **kwargs):
        with self.open(method, path, **kwargs) as response:
            return response.code, response.headers, read_limited(response, 1024 * 1024)

    def json(self, method, path, expected=(200,), **kwargs):
        status, _, data = self.request(method, path, **kwargs)
        if status not in expected:
            raise ClientError("HTTP_ERROR", "Neo returned HTTP " + str(status) + ".", http_status=status, operation=path.split("?")[0])
        return object_json(data)


def private_fd(path, flags):
    fd = os.open(path, flags | os.O_NOFOLLOW, 0o600)
    mode = os.fstat(fd)
    if not stat.S_ISREG(mode.st_mode) or mode.st_uid != os.getuid() or mode.st_mode & 0o077:
        os.close(fd)
        raise ClientError("UNSAFE_STORAGE", "Credential file must be a private user-owned regular file.")
    return fd


class StateStore:
    def __init__(self, directory):
        self.directory = Path(directory).expanduser()
        if not self.directory.is_absolute():
            raise ClientError("UNSAFE_STORAGE", "State directory must be absolute.")
        self.directory.mkdir(mode=0o700, parents=True, exist_ok=True)
        mode = self.directory.lstat()
        if not stat.S_ISDIR(mode.st_mode) or mode.st_uid != os.getuid() or mode.st_mode & 0o077:
            raise ClientError("UNSAFE_STORAGE", "State directory must be private and user-owned (0700).")
        self.path = self.directory / "client.json"

    @contextlib.contextmanager
    def locked(self):
        fd = private_fd(self.directory / "client.lock", os.O_CREAT | os.O_RDWR)
        try:
            fcntl.flock(fd, fcntl.LOCK_EX)
            yield
        finally:
            os.close(fd)

    def load(self):
        try:
            fd = private_fd(self.path, os.O_RDONLY)
        except FileNotFoundError:
            return {"origin": ORIGIN, "device_id": str(uuid.uuid4())}
        with os.fdopen(fd, "rb") as f:
            value = object_json(f.read(1024 * 1024))
        try:
            uuid.UUID(value["device_id"])
            if value["origin"] != ORIGIN:
                raise ValueError()
        except (ValueError, KeyError, TypeError, AttributeError):
            raise ClientError("INVALID_STATE", "Stored client identity is invalid or bound to another origin.") from None
        return value

    def save(self, value):
        fd, temporary = tempfile.mkstemp(prefix=".state-", dir=self.directory)
        try:
            with os.fdopen(fd, "w", encoding="utf-8") as f:
                json.dump(value, f, separators=(",", ":"))
                f.flush()
                os.fsync(f.fileno())
            os.replace(temporary, self.path)
            dfd = os.open(self.directory, os.O_RDONLY)
            try:
                os.fsync(dfd)
            finally:
                os.close(dfd)
        finally:
            if os.path.exists(temporary):
                os.unlink(temporary)


class OAuth:
    def __init__(self, transport, store):
        self.transport, self.store = transport, store

    def block(self, state, reason):
        state.pop("pending", None)
        state.pop("grant", None)
        state["blocked"] = reason
        self.store.save(state)
        raise ClientError("AUTH_REQUIRED", reason + " Ask the owner before using --retry-pairing.")

    def pending_error(self, pending):
        raise ClientError("PAIRING_PENDING", "Compare this code with the Mac popup, approve only if trusted, then rerun the same command.",
                          verification_code=pending["verification_code"], expires_at=pending["expires_at"])

    def start_pairing(self, state):
        client = self.transport.json("POST", "/register", expected=(201,), json_body={
            "client_name": "Neo MCP client: " + state["device_id"],
            "redirect_uris": [CALLBACK], "grant_types": ["authorization_code", "refresh_token"],
            "response_types": ["code"], "token_endpoint_auth_method": "none"})
        client_id = require_string(client, "client_id")
        verifier, nonce = secrets.token_urlsafe(32), secrets.token_urlsafe(32)
        challenge = base64.urlsafe_b64encode(hashlib.sha256(verifier.encode()).digest()).rstrip(b"=").decode()
        query = urlencode({"response_type": "code", "client_id": client_id, "redirect_uri": CALLBACK,
                           "code_challenge": challenge, "code_challenge_method": "S256",
                           "scope": "mcp", "resource": ORIGIN + "/mcp", "state": nonce})
        status, _, page = self.transport.request("GET", "/authorize?" + query)
        if status != 200:
            raise ClientError("AUTH_ERROR", "Neo authorization request failed.", http_status=status)
        parser = RIDParser()
        parser.feed(page.decode("utf-8"))
        if len(parser.rids) != 1 or not re.fullmatch(r"[A-Za-z0-9_-]{1,128}", parser.rids[0]):
            raise ClientError("INVALID_RESPONSE", "Neo authorization request ID is invalid.")
        rid = parser.rids[0]
        verification_code = f"{secrets.randbelow(1_000_000):06d}"
        # If the request is interrupted, it may have already displayed a popup.
        # Persist a blocked marker before submission so retry cannot spam consent.
        state["blocked"] = "Previous pairing request did not complete."
        self.store.save(state)
        request_started_at = time.time()
        requested = self.transport.json("POST", "/mcp/pair/request", expected=(202,), json_body={
            "rid": rid, "device_id": state["device_id"], "verification_code": verification_code})
        ticket = require_string(requested, "id")
        if not re.fullmatch(r"[A-Za-z0-9_-]{43}", ticket) or requested.get("status") != "pending":
            raise ClientError("INVALID_RESPONSE", "Neo pairing response is invalid.")
        state.pop("blocked", None)
        pending = {"client_id": client_id, "rid": rid, "verifier": verifier, "nonce": nonce,
                   "ticket": ticket, "verification_code": verification_code,
                   "expires_at": request_started_at + PAIR_TTL}
        state["pending"] = pending
        self.store.save(state)
        self.pending_error(pending)

    def finish_pairing(self, state, pending):
        if time.time() >= pending["expires_at"]:
            self.block(state, "Previous pairing expired.")
        status, _, data = self.transport.request("GET", "/mcp/pair/status?" + urlencode({"id": pending["ticket"]}))
        if status == 404:
            self.block(state, "Previous pairing is no longer available.")
        if status != 200:
            raise ClientError("HTTP_ERROR", "Neo pairing status request failed.", http_status=status)
        value = object_json(data)
        if value.get("status") == "pending":
            self.pending_error(pending)
        if value.get("status") == "denied":
            self.block(state, "Pairing was denied or expired on Neo Master.")
        if value.get("status") != "approved":
            raise ClientError("INVALID_RESPONSE", "Unknown Neo pairing status.")
        voucher = require_string(value, "voucher")
        status, headers, _ = self.transport.request("POST", "/authorize", form={"rid": pending["rid"], "token": voucher})
        if status != 302:
            self.block(state, "Approved pairing could not be exchanged.")
        location = urlsplit(headers.get("Location", ""))
        expected = urlsplit(CALLBACK)
        query = parse_qs(location.query, keep_blank_values=True)
        if ((location.scheme, location.netloc, location.path) != (expected.scheme, expected.netloc, expected.path)
                or location.fragment or query.get("state") != [pending["nonce"]]
                or query.get("iss") != [ORIGIN] or len(query.get("code", [])) != 1
                or not query["code"][0]):
            self.block(state, "OAuth callback validation failed.")
        status, _, data = self.transport.request("POST", "/token", form={
            "grant_type": "authorization_code", "client_id": pending["client_id"], "redirect_uri": CALLBACK,
            "code": query["code"][0], "code_verifier": pending["verifier"]})
        if status != 200:
            self.block(state, "OAuth code exchange failed.")
        return self.save_grant(state, pending["client_id"], object_json(data))

    def save_grant(self, state, client_id, value, old_refresh=None):
        access, refresh = require_string(value, "access_token"), require_string(value, "refresh_token")
        ttl = value.get("expires_in")
        if type(ttl) is not int or not 1 <= ttl <= 3600 or refresh == old_refresh:
            raise ClientError("INVALID_RESPONSE", "OAuth lifetime or refresh rotation is invalid.")
        now = time.time()
        state.pop("pending", None)
        state.pop("blocked", None)
        state["grant"] = {"client_id": client_id, "access_token": access, "refresh_token": refresh,
                          "expires_at": now + ttl, "refresh_expires_at": now + REFRESH_TTL}
        self.store.save(state)
        return access

    def ensure(self, retry_pairing=False, rejected_access=None):
        with self.store.locked():
            state = self.store.load()
            if state.get("blocked"):
                if not retry_pairing:
                    raise ClientError("AUTH_REQUIRED", state["blocked"] + " Ask the owner before using --retry-pairing.")
                state.pop("blocked")
                self.store.save(state)
            if state.get("pending"):
                return self.finish_pairing(state, state["pending"])
            grant = state.get("grant")
            if not grant:
                self.store.save(state)
                return self.start_pairing(state)
            if grant["expires_at"] > time.time() + 120 and grant["access_token"] != rejected_access:
                return grant["access_token"]
            status, _, data = self.transport.request("POST", "/token", form={
                "grant_type": "refresh_token", "client_id": grant["client_id"], "refresh_token": grant["refresh_token"]})
            if status == 200:
                return self.save_grant(state, grant["client_id"], object_json(data), grant["refresh_token"])
            if status in (400, 401) and object_json(data).get("error") == "invalid_grant":
                # Neo does not distinguish expiry from revocation. A grant known
                # to have reached its advertised inactivity lifetime may pair;
                # reject an unexpectedly invalid grant unless the owner asks.
                if time.time() >= grant["refresh_expires_at"] or retry_pairing:
                    state.pop("grant")
                    self.store.save(state)
                    return self.start_pairing(state)
                self.block(state, "Renewable authorization was rejected or revoked.")
            raise ClientError("REFRESH_FAILED", "Neo refresh failed; credential preserved for a later attempt.", http_status=status)


def parse_rpc(response, request_id):
    status = response.code
    if status == 401:
        raise ClientError("UNAUTHORIZED", "Neo rejected the access token.", http_status=401)
    if not 200 <= status < 300:
        raise ClientError("HTTP_ERROR", "Neo MCP returned HTTP " + str(status) + ".", http_status=status)
    if request_id is None:
        return None
    if "text/event-stream" in response.headers.get("Content-Type", "").lower():
        event, seen = [], 0
        while True:
            line = response.readline(MAX_BODY + 1)
            seen += len(line)
            if seen > MAX_BODY:
                raise ClientError("RESPONSE_TOO_LARGE", "MCP event stream exceeded the response limit.")
            if not line:
                break
            if line.strip() == b"":
                if event:
                    candidate = object_json(b"\n".join(event))
                    if candidate.get("id") == request_id:
                        return candidate
                    event = []
            elif line.startswith(b"data:"):
                event.append(line[5:].lstrip(b" ").rstrip(b"\r\n"))
        raise ClientError("INVALID_RESPONSE", "MCP event stream ended without the matching response.")
    return object_json(read_limited(response))


class MCP:
    def __init__(self, transport, access):
        self.transport, self.access = transport, access
        self.protocol, self.session, self.request_id = "2025-03-26", None, 0

    def rpc(self, method, params=None, notify=False):
        body = {"jsonrpc": "2.0", "method": method, "params": params or {}}
        request_id = None
        if not notify:
            self.request_id += 1
            request_id = body["id"] = self.request_id
        headers = {"Authorization": "Bearer " + self.access,
                   "Accept": "application/json, text/event-stream"}
        if method != "initialize":
            headers["MCP-Protocol-Version"] = self.protocol
        if self.session:
            headers["Mcp-Session-Id"] = self.session
        try:
            with self.transport.open("POST", "/mcp", json_body=body, headers=headers, timeout=120) as response:
                result = parse_rpc(response, request_id)
                if method == "initialize":
                    self.session = response.headers.get("Mcp-Session-Id")
        except (OSError, TimeoutError):
            raise ClientError("NETWORK_ERROR", "MCP response interrupted; do not blindly retry a tool call.") from None
        if notify:
            return None
        if result.get("jsonrpc") != "2.0" or result.get("id") != request_id:
            raise ClientError("INVALID_RESPONSE", "MCP response ID/protocol did not match.")
        if "error" in result:
            # Error code is useful; arbitrary server text could contain secrets.
            error = result["error"]
            raise ClientError("MCP_ERROR", "Neo returned a JSON-RPC error.", rpc_code=error.get("code") if isinstance(error, dict) else None)
        if not isinstance(result.get("result"), dict):
            raise ClientError("INVALID_RESPONSE", "MCP response is missing its result.")
        return result["result"]

    def initialize(self):
        result = self.rpc("initialize", {"protocolVersion": self.protocol, "capabilities": {},
                                         "clientInfo": {"name": "neo-mcp.py", "version": VERSION}})
        selected = result.get("protocolVersion")
        if selected not in ("2025-03-26", "2025-06-18", "2025-11-25"):
            raise ClientError("INVALID_RESPONSE", "Neo negotiated an unsupported MCP protocol.")
        self.protocol = selected
        self.rpc("notifications/initialized", notify=True)

    def tools(self):
        tools, cursor, seen = [], None, set()
        while True:
            result = self.rpc("tools/list", {"cursor": cursor} if cursor else {})
            page = result.get("tools")
            if not isinstance(page, list):
                raise ClientError("INVALID_RESPONSE", "MCP tools/list returned no tools array.")
            tools.extend(page)
            cursor = result.get("nextCursor")
            if not cursor:
                return {"tools": tools}
            if not isinstance(cursor, str) or cursor in seen or len(seen) >= 100:
                raise ClientError("INVALID_RESPONSE", "Invalid MCP pagination.")
            seen.add(cursor)

    def call(self, name, arguments):
        return self.rpc("tools/call", {"name": name, "arguments": arguments})


def run(args):
    directory = os.environ.get("NEO_MCP_STATE_DIR", str(Path.home() / ".neo-mcp"))
    oauth = OAuth(Transport(), StateStore(directory))
    access = oauth.ensure(args.retry_pairing)
    client = MCP(oauth.transport, access)
    try:
        client.initialize()
    except ClientError as error:
        if error.code != "UNAUTHORIZED":
            raise
        # Only replay initialization, never an actual tools/call.
        client = MCP(oauth.transport, oauth.ensure(rejected_access=access))
        client.initialize()
    if args.command == "tools":
        return client.tools()
    return client.call(args.tool, args.arguments)


def main(argv=None):
    parser = argparse.ArgumentParser(description="Standalone Neo MCP client; authorization is on demand.")
    parser.add_argument("--retry-pairing", action="store_true", help="Only with explicit owner request after denied/invalid pairing.")
    commands = parser.add_subparsers(dest="command", required=True)
    commands.add_parser("tools", help="Discover enabled remote tools.")
    call = commands.add_parser("call", help="Call one MCP tool.")
    call.add_argument("tool")
    call.add_argument("--args-file", help="JSON arguments file; '-' reads stdin; default is {}.")
    args = parser.parse_args(argv)
    try:
        args.arguments = {}
        if args.command == "call" and args.args_file:
            if args.args_file == "-":
                args.arguments = object_json(sys.stdin.buffer.read(MAX_BODY))
            else:
                with open(args.args_file, "rb") as f:
                    args.arguments = object_json(f.read(MAX_BODY))
        result = run(args)
        print(json.dumps(result, ensure_ascii=False))
        return 1 if result.get("isError") is True else 0
    except ClientError as error:
        print(json.dumps(error.result(), ensure_ascii=False))
        return 1
    except (OSError, ValueError, KeyError, TypeError, AttributeError):
        # Never dump environment variables, URLs, credential-state values or tracebacks.
        print(json.dumps({"error": {"code": "LOCAL_ERROR", "message": "Invalid local state/input or local I/O failure."}}))
        return 1
    except KeyboardInterrupt:
        print(json.dumps({"error": {"code": "INTERRUPTED", "message": "Operation interrupted; do not blindly replay a tool call."}}))
        return 130


if __name__ == "__main__":
    sys.exit(main())

