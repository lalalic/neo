import contextlib
import importlib.util
import io
import json
import os
from pathlib import Path
import tempfile
import time
import unittest
from urllib.parse import parse_qs, urlsplit, urlencode

spec = importlib.util.spec_from_file_location("neo_mcp", Path(__file__).resolve().parent.parent / "neo-mcp.py")
neo = importlib.util.module_from_spec(spec)
spec.loader.exec_module(neo)


class Response(io.BytesIO):
    def __init__(self, value, status=200, headers=None):
        super().__init__(value if isinstance(value, bytes) else json.dumps(value).encode())
        self.code = status
        self.headers = headers or {"Content-Type": "application/json"}


class Fixture:
    def __init__(self):
        self.pair_count = self.refresh_count = self.call_count = 0
        self.verdict = "pending"
        self.invalid_refresh = False
        self.nonce = None
        self.wrong_state = False
        self.unauthorized = False
        self.sse = False

    def request(self, method, path, **kwargs):
        if path.startswith("/authorize?"):
            self.nonce = parse_qs(urlsplit(path).query)["state"][0]
            self.challenge = parse_qs(urlsplit(path).query)["code_challenge"][0]
            return 200, {}, b'<input type="hidden" name="rid" value="fixture-rid">'
        if path.startswith("/mcp/pair/status?"):
            result = {"status": self.verdict}
            if self.verdict == "approved":
                result["voucher"] = "fixture-voucher"
            return 200, {}, json.dumps(result).encode()
        if path == "/authorize":
            assert kwargs["form"] == {"rid": "fixture-rid", "token": "fixture-voucher"}
            query = urlencode({"code": "fixture-code", "state": self.nonce if not self.wrong_state else "wrong", "iss": neo.ORIGIN})
            return 302, {"Location": neo.CALLBACK + "?" + query}, b""
        if path == "/token":
            form = kwargs["form"]
            if form["grant_type"] == "authorization_code":
                challenge = neo.base64.urlsafe_b64encode(neo.hashlib.sha256(form["code_verifier"].encode()).digest()).rstrip(b"=").decode()
                assert challenge == self.challenge
                return 200, {}, b'{"access_token":"fake-access-0","refresh_token":"fake-refresh-0","expires_in":3600}'
            self.refresh_count += 1
            if self.invalid_refresh:
                return 400, {}, b'{"error":"invalid_grant"}'
            assert form["refresh_token"] == "fake-refresh-0"
            return 200, {}, b'{"access_token":"fake-access-1","refresh_token":"fake-refresh-1","expires_in":3600}'
        raise AssertionError((method, path))

    def json(self, method, path, **kwargs):
        if path == "/register":
            assert kwargs["json_body"]["client_name"].startswith("Neo MCP client: ")
            return {"client_id": "fixture-client"}
        if path == "/mcp/pair/request":
            self.pair_count += 1
            assert kwargs["json_body"]["rid"] == "fixture-rid"
            assert len(kwargs["json_body"]["verification_code"]) == 6
            return {"id": "a" * 43, "status": "pending"}
        raise AssertionError(path)

    def open(self, method, path, **kwargs):
        assert path == "/mcp" and method == "POST"
        assert kwargs["headers"]["Authorization"].startswith("Bearer fake-access-")
        body = kwargs["json_body"]
        operation = body["method"]
        if operation == "initialize":
            if self.unauthorized:
                return Response({}, status=401)
            return Response({"jsonrpc": "2.0", "id": body["id"], "result": {"protocolVersion": "2025-03-26"}},
                            headers={"Content-Type": "application/json", "Mcp-Session-Id": "test-session"})
        assert kwargs["headers"]["Mcp-Session-Id"] == "test-session"
        if operation == "notifications/initialized":
            return Response(b"", 202)
        if operation == "tools/list":
            result = {"tools": [{"name": "fixture", "inputSchema": {"type": "object"}}]}
        elif operation == "tools/call":
            self.call_count += 1
            result = {"content": [{"type": "text", "text": "fixture"}]}
        else:
            raise AssertionError(operation)
        doc = {"jsonrpc": "2.0", "id": body["id"], "result": result}
        if self.sse:
            return Response(b": keepalive\n\ndata: " + json.dumps(doc).encode() + b"\n\n",
                            headers={"Content-Type": "text/event-stream"})
        return Response(doc)


class Tests(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.store = neo.StateStore(Path(self.tmp.name) / "private")
        self.fixture = Fixture()
        self.oauth = neo.OAuth(self.fixture, self.store)

    def tearDown(self):
        self.tmp.cleanup()

    def expect(self, code, fn):
        with self.assertRaises(neo.ClientError) as ctx:
            fn()
        self.assertEqual(ctx.exception.code, code)
        return ctx.exception.result()

    def approve(self):
        result = self.expect("PAIRING_PENDING", self.oauth.ensure)
        self.assertRegex(result["error"]["verification_code"], r"^\d{6}$")
        self.assertNotIn("fixture-rid", json.dumps(result))
        # Simulate an independent client process with the same private store.
        self.oauth = neo.OAuth(self.fixture, neo.StateStore(self.store.directory))
        self.expect("PAIRING_PENDING", self.oauth.ensure)
        self.assertEqual(self.fixture.pair_count, 1)
        self.fixture.verdict = "approved"
        self.assertEqual(self.oauth.ensure(), "fake-access-0")

    def expire_access(self, expired_refresh=False):
        state = self.store.load()
        state["grant"]["expires_at"] = time.time() - 5
        if expired_refresh:
            state["grant"]["refresh_expires_at"] = time.time() - 5
        self.store.save(state)

    def test_pair_refresh_mcp_and_secure_persistence(self):
        self.approve()
        self.assertEqual(self.store.path.stat().st_mode & 0o777, 0o600)
        self.assertEqual(self.store.directory.stat().st_mode & 0o777, 0o700)
        self.assertEqual(self.oauth.ensure(), "fake-access-0")
        self.assertEqual(self.fixture.refresh_count, 0)
        self.expire_access()
        access = self.oauth.ensure()
        self.assertEqual(access, "fake-access-1")
        self.assertEqual(self.store.load()["grant"]["refresh_token"], "fake-refresh-1")
        self.assertEqual(self.fixture.refresh_count, 1)
        client = neo.MCP(self.fixture, access)
        client.initialize()
        self.assertEqual(client.tools()["tools"][0]["name"], "fixture")
        self.fixture.sse = True
        self.assertEqual(client.call("fixture", {})["content"][0]["text"], "fixture")
        self.assertEqual(self.fixture.call_count, 1)

    def test_denied_does_not_repeat(self):
        self.expect("PAIRING_PENDING", self.oauth.ensure)
        self.fixture.verdict = "denied"
        self.expect("AUTH_REQUIRED", self.oauth.ensure)
        self.expect("AUTH_REQUIRED", self.oauth.ensure)
        self.assertEqual(self.fixture.pair_count, 1)
        self.expect("PAIRING_PENDING", lambda: self.oauth.ensure(retry_pairing=True))
        self.assertEqual(self.fixture.pair_count, 2)

    def test_revoked_before_expiry_does_not_repeat(self):
        self.approve()
        self.expire_access()
        self.fixture.invalid_refresh = True
        self.expect("AUTH_REQUIRED", self.oauth.ensure)
        self.expect("AUTH_REQUIRED", self.oauth.ensure)
        self.assertEqual(self.fixture.pair_count, 1)

    def test_refresh_expired_can_pair_again(self):
        self.approve()
        self.expire_access(expired_refresh=True)
        self.fixture.invalid_refresh = True
        self.expect("PAIRING_PENDING", self.oauth.ensure)
        self.assertEqual(self.fixture.pair_count, 2)

    def test_reject_callback_state_mismatch(self):
        self.expect("PAIRING_PENDING", self.oauth.ensure)
        self.fixture.verdict = "approved"
        self.fixture.wrong_state = True
        self.expect("AUTH_REQUIRED", self.oauth.ensure)
        self.assertNotIn("grant", self.store.load())

    def test_expired_pending_does_not_create_new_popup(self):
        self.expect("PAIRING_PENDING", self.oauth.ensure)
        state = self.store.load()
        state["pending"]["expires_at"] = time.time() - 1
        self.store.save(state)
        self.expect("AUTH_REQUIRED", self.oauth.ensure)
        self.assertEqual(self.fixture.pair_count, 1)

    def test_unsafe_store_rejected(self):
        path = Path(self.tmp.name) / "unsafe"
        path.mkdir(mode=0o755)
        self.expect("UNSAFE_STORAGE", lambda: neo.StateStore(path))

    def test_identifies_client_with_truthful_user_agent(self):
        class Opener:
            def open(self, request, timeout):
                self.request = request
                return Response({})
        transport = neo.Transport()
        transport.opener = Opener()
        transport.request("GET", "/.well-known/oauth-authorization-server")
        self.assertIn("NeoMCP/", transport.opener.request.get_header("User-agent"))
        self.assertIn("Python", transport.opener.request.get_header("User-agent"))

    def test_no_redirect(self):
        self.assertIsNone(neo.NoRedirect().redirect_request(None, None, None, None, None, None))


if __name__ == "__main__":
    unittest.main()

