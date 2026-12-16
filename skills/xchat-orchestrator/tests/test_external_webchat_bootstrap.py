"""Capability contracts for portable MCP and separate DeepSeek REST web chat bootstrap."""
from pathlib import Path
import ast
from urllib.parse import parse_qs, urlparse
import json
import re
import unittest

ROOT = Path(__file__).resolve().parents[3]
PORTABLE = ast.get_docstring(ast.parse((ROOT / "scripts/neo-mcp.py").read_text(encoding="utf-8")))
DEEPSEEK = (ROOT / "docs/deepseek/bootstrap.md").read_text(encoding="utf-8")
PARENT = (ROOT / "skills/xchat-orchestrator/references/external-child-bootstrap.md").read_text(encoding="utf-8")
OPERATOR = (ROOT / "docs/interactive-mcp-access.md").read_text(encoding="utf-8")
PORTABLE_URL = "https://my.neo.qili2.com/files/neo-mcp.py"
PORTABLE_START = "bootstrap chat from " + PORTABLE_URL
DEEPSEEK_START = "bootstrap with neo.qili2.com/files/deepseek/bootstrap.md"


class ExternalWebchatBootstrapTests(unittest.TestCase):
    def test_portable_and_independent_get_starters(self):
        self.assertIn(PORTABLE_URL, PORTABLE)
        self.assertIn(DEEPSEEK_START, DEEPSEEK)
        for text in (PARENT, OPERATOR):
            self.assertIn(PORTABLE_START, text)
            self.assertIn(DEEPSEEK_START, text)
        self.assertIn("https://my.neo.qili2.com/mcp/rest/<TOKEN>", DEEPSEEK)
        self.assertFalse((ROOT / "docs/z-chat/bootstrap.md").exists())
        self.assertFalse((ROOT / "website/files/z-chat/bootstrap.md").exists())

    def test_portable_uses_client_commands_and_private_pairing(self):
        self.assertIn("python3 neo-mcp.py tools", PORTABLE)
        self.assertIn("python3 neo-mcp.py call status", PORTABLE)
        self.assertIn("PAIRING_PENDING", PORTABLE)
        self.assertIn("verification_code", PORTABLE)
        self.assertIn("private, persistent", PORTABLE)
        self.assertNotIn("neo mcp token issue", PORTABLE)
        self.assertNotIn("Authorization: Bearer", PORTABLE)
        self.assertNotIn("NEO_BOOTSTRAP_PASS", PORTABLE)
        self.assertNotIn("/mcp/rest/", PORTABLE)

    def test_deepseek_uses_rest_get_only_no_mcp_post(self):
        self.assertIn("REST GET only", DEEPSEEK)
        self.assertIn("GET-only", DEEPSEEK)
        self.assertIn("https://my.neo.qili2.com/mcp/rest/<TOKEN>", DEEPSEEK)
        self.assertIn("/mcp/rest/<TOKEN>/status", DEEPSEEK)
        self.assertIn("NEO_TOOL_UNAVAILABLE", DEEPSEEK)
        self.assertNotIn('"method":"tools/list"', DEEPSEEK)
        self.assertNotIn('"method":"tools/call"', DEEPSEEK)
        self.assertNotIn("Authorization: Bearer", DEEPSEEK)
        self.assertNotIn("fallback to POST", DEEPSEEK)
        self.assertNotRegex(DEEPSEEK, r"https://neoy\.qili2\.com/mcp(?!/rest)")

    def test_deepseek_url_example_encodes_valid_shell_arguments(self):
        url = re.search(r"https://my\.neo\.qili2\.com/mcp/rest/<TOKEN>/shell\?args=\S+", DEEPSEEK)
        self.assertIsNotNone(url)
        parsed = urlparse(url.group(0))
        self.assertEqual(parsed.path, "/mcp/rest/<TOKEN>/shell")
        arguments = json.loads(parse_qs(parsed.query)["args"][0])
        self.assertEqual(arguments, {"command": "exec", "args": {"command": "neo bootstrap"}})
        self.assertIn('"command":"read"', DEEPSEEK)
        self.assertIn('"encoding":"utf8"', DEEPSEEK)

    def test_four_evidence_gates_and_discovered_skill_loading(self):
        for text in (PORTABLE, DEEPSEEK):
            self.assertIn("neo bootstrap", text)
            self.assertIn("xchat-orchestrator", text)
            self.assertIn("absolutePath", text)
            self.assertIn("Relay Job", text)
            self.assertIn("status", text)
        self.assertIn("wait", PORTABLE)
        self.assertIn("actual blocker", PORTABLE)
        self.assertIn("same verified child thread", PARENT)
        self.assertIn("Only after verification", PARENT)

    def test_no_live_credentials_in_public_docs(self):
        for text in (PORTABLE, DEEPSEEK):
            self.assertNotRegex(text, r"(?i)(?:api_key|bearer)\s*[:=]\s*sk-[a-z0-9]{16,}")
            self.assertNotRegex(text, r"\bsk-[A-Za-z0-9_-]{25,}\b")
        self.assertIn("short-lived", PARENT)
        self.assertIn("second private turn", PARENT)
        self.assertIn("no parent token handoff", PARENT)


if __name__ == "__main__":
    unittest.main()
