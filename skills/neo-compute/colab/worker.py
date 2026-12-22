"""Interactive one-shot Neo Compute notebook adapter; no network listener or polling."""
import base64
import hashlib
import hmac
import json
import os
from pathlib import Path
import re
import subprocess
import sys
import tempfile

PROTOCOL = "neo-gpu-v1"
LIMIT = 64 * 1024 * 1024
WIRE_LIMIT = 128 * 1024 * 1024
NAME = re.compile(r"[A-Za-z][A-Za-z0-9_-]{0,63}(?:\.[A-Za-z0-9]{1,10})?\Z")

def key_from_hex(token):
    key = bytes.fromhex(token.strip())
    if len(key) != 32:
        raise ValueError("Invalid job token")
    return key

def seal(payload, key):
    raw = json.dumps(payload, separators=(",", ":")).encode()
    return json.dumps({"payload": base64.b64encode(raw).decode(),
                       "mac": hmac.new(key, raw, hashlib.sha256).hexdigest()}).encode()

def unseal(wire, key):
    if len(wire) > WIRE_LIMIT:
        raise ValueError("Job envelope too large")
    envelope = json.loads(wire)
    raw = base64.b64decode(envelope["payload"], validate=True)
    if not hmac.compare_digest(envelope["mac"], hmac.new(key, raw, hashlib.sha256).hexdigest()):
        raise ValueError("Job authentication failed")
    return json.loads(raw)

def execute(wire, token, source):
    """Run the explicitly reviewed notebook adapter once; return authenticated output."""
    key = key_from_hex(token)
    job = unseal(wire, key)
    if job["service"] != PROTOCOL or job["kind"] != "colab-request":
        raise ValueError("Invalid job protocol")
    if hashlib.sha256(source.encode()).hexdigest() != job["scriptSha256"]:
        raise ValueError("Notebook adapter does not match this job")
    names = job["outputs"]
    if not names or len(set(names)) != len(names) or not all(NAME.fullmatch(n) for n in names):
        raise ValueError("Invalid outputs")
    timeout = job["maxSeconds"]
    if type(timeout) is not int or not 180 <= timeout <= 1800:
        raise ValueError("Invalid job timeout")
    with tempfile.TemporaryDirectory(prefix="neo-colab-") as folder:
        root = Path(folder)
        inp, out = root / "input", root / "output"
        inp.mkdir()
        out.mkdir()
        total = 0
        for name, value in job["inputs"].items():
            if not NAME.fullmatch(name):
                raise ValueError("Invalid input name")
            data = base64.b64decode(value, validate=True)
            total += len(data)
            if not data or total > LIMIT:
                raise ValueError("Input byte limit exceeded")
            (inp / name).write_bytes(data)
        script = root / "workload.py"
        script.write_text(source, encoding="utf-8")
        env = dict(os.environ, NEO_GPU_INPUT_DIR=str(inp), NEO_GPU_OUTPUT_DIR=str(out))
        subprocess.run([sys.executable, str(script)], cwd=root, env=env, check=True, timeout=timeout)
        result = {}
        total = 0
        for name in names:
            path = out / name
            if path.is_symlink() or not path.is_file():
                raise ValueError("Missing regular output: " + name)
            size = path.stat().st_size
            total += size
            if not size or total > LIMIT:
                raise ValueError("Output byte limit exceeded")
            result[name] = base64.b64encode(path.read_bytes()).decode()
        return seal({"service": PROTOCOL, "kind": "colab-result",
                     "jobId": job["jobId"], "phase": "completed", "outputs": result}, key)
