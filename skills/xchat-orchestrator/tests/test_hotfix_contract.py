"""XChat rules are a small harness document, not a mandatory orchestrator skill."""
from pathlib import Path
import unittest

ROOT = Path(__file__).resolve().parents[1]
BOOTSTRAP = (ROOT / "xchat-bootstrap.md").read_text(encoding="utf-8")
CUSTOM = (ROOT / "references/web-custom-instructions.md").read_text(encoding="utf-8")


class XChatHarnessContractTests(unittest.TestCase):
    def test_bootstrap_is_small_and_not_relay_or_project_dependent(self):
        self.assertLess(len(BOOTSTRAP.splitlines()), 60)
        self.assertIn("Do not duplicate tool discovery or infer a repository from ChatGPT Project/Space", CUSTOM)
        self.assertIn("neo bootstrap", CUSTOM)
        self.assertIn("run `neo bootstrap` once", CUSTOM)
        self.assertIn("If Neo is unavailable", CUSTOM)
        self.assertIn("Legacy Default Instructions compatibility", BOOTSTRAP)
        self.assertIn("Do not invoke it again when reading the generated output", BOOTSTRAP)
        self.assertNotIn("Read `/Users/chengli/Workspace/neo/skills/xchat-orchestrator/SKILL.md`", BOOTSTRAP)
        self.assertIn("Do not infer a repository from Project/Space", BOOTSTRAP)

    def test_hotfix_is_execution_behavior_not_a_skill_or_relay_job(self):
        self.assertIn("**hotfix**", BOOTSTRAP)
        self.assertIn("no Relay Job/Task or managed PR", BOOTSTRAP)
        self.assertIn("implement → review → fix → review → fix", BOOTSTRAP)
        self.assertIn("merge → live → clean", BOOTSTRAP)
        self.assertIn(".worktrees/orchestrator/", BOOTSTRAP)

    def test_relay_skill_loaded_only_for_managed_work(self):
        self.assertIn("load the discovered `agents-relay` Skill", BOOTSTRAP)
        self.assertIn("An explicit Relay request overrides", BOOTSTRAP)

    def test_external_ai_child_bootstrap_is_on_demand_and_transport_neutral(self):
        ref = (ROOT / "references/external-child-bootstrap.md").read_text(encoding="utf-8")
        portable = (ROOT.parents[1] / "scripts/neo-mcp.py").read_text(encoding="utf-8")
        deepseek = (ROOT.parents[1] / "docs/deepseek/bootstrap.md").read_text(encoding="utf-8")
        self.assertIn("references/external-child-bootstrap.md", BOOTSTRAP)
        self.assertIn("different AI website", ref)
        self.assertIn("Generic WebHelm platform Actions", ref)
        self.assertIn("https://my.neo.qili2.com/files/neo-mcp.py", ref)
        self.assertIn("neo.qili2.com/files/deepseek/bootstrap.md", ref)
        self.assertIn("neo mcp token issue", ref)
        self.assertIn("Only after verification", ref)
        self.assertIn("same verified child thread", ref)
        self.assertIn("xchat-orchestrator/SKILL.md", ref)
        self.assertIn("PAIRING_PENDING", portable)
        self.assertNotIn("NEO_BOOTSTRAP_PASS", portable)
        self.assertIn("NEO_AUTH_REQUIRED", deepseek)
        self.assertIn("MCP tools/list and tools/call", ref)
        self.assertIn("REST GET", ref)
        self.assertNotIn("neo.qili2.com", BOOTSTRAP)

    def test_chatgpt_submission_is_discovered_through_webhelm(self):
        self.assertIn("use the discovered `webhelm` Skill and its platform Action contracts", BOOTSTRAP)
        self.assertIn("Use `chatgpt_self` only for current conversation identity", BOOTSTRAP)
        self.assertNotIn("Neo ChatGPT turn/thread commands", BOOTSTRAP)

    def test_skill_catalog_and_tools_not_duplicated(self):
        self.assertIn("neo skill list", BOOTSTRAP)
        self.assertIn("MCP already provides tools", BOOTSTRAP)
        self.assertIn("Load the selected `SKILL.md` only when relevant", BOOTSTRAP)
        self.assertIn("`name`, `description`, and `absolutePath`", BOOTSTRAP)
        self.assertIn("`/skill-name [task]`", BOOTSTRAP)
        self.assertIn("`#skill-name [task]` remains a compatibility alias", BOOTSTRAP)
        self.assertIn("Neo MCP already provides tools", CUSTOM)
        self.assertNotIn("Bearer", CUSTOM)
        self.assertNotIn("ASD-STE100", CUSTOM)
        self.assertNotIn("pm2", CUSTOM)


    def test_design_markcut_opens_webhelm_not_inline_mcp_app(self):
        skill = (ROOT.parents[1] / "skills/design-markcut/SKILL.md").read_text(encoding="utf-8")
        self.assertIn("`/design-markcut`", BOOTSTRAP)
        self.assertIn("A visible inline `markcut.preview` widget is **not** evidence", BOOTSTRAP)
        self.assertIn("design_mode.enter()", BOOTSTRAP)
        self.assertIn("neo cluster invoke", skill)
        self.assertIn("File Server", skill)
        self.assertIn("Do not", skill)
        self.assertIn("If no browser-reachable Player exists", skill)
        self.assertIn("not proof of a WebHelm-managed browser tab", skill)

    def test_slash_commands_are_agent_interpreted_without_platform_adapter(self):
        self.assertIn("that actually reaches this chat", BOOTSTRAP)
        self.assertIn("Platform-native slash commands may be intercepted", BOOTSTRAP)
        self.assertIn("do not require platform UI adapters", BOOTSTRAP)
        self.assertIn("`/skill skill-name [task]`", BOOTSTRAP)
        self.assertIn("`/skills`", BOOTSTRAP)
        self.assertIn("`/agents`", BOOTSTRAP)
        self.assertIn("`/agent name [task]`", BOOTSTRAP)
        self.assertIn("`neo agent list`", BOOTSTRAP)
        self.assertIn("Selection does not impersonate a worker", BOOTSTRAP)
        self.assertIn("Never guess unknown or ambiguous Skill/Agent names", BOOTSTRAP)


if __name__ == "__main__":
    unittest.main()
