import importlib.util
import pathlib
import unittest
spec = importlib.util.spec_from_file_location("launch", pathlib.Path(__file__).parents[1] / "scripts/launch.py")
launch = importlib.util.module_from_spec(spec)
spec.loader.exec_module(launch)

class LaunchTests(unittest.TestCase):
    def ready(self):
        return {k: "fixture:" + k for k in ("route_evidence", "eligibility_evidence", "supply_evidence",
            "compliance_evidence", "economics_evidence", "fulfillment_evidence", "draft_evidence",
            "order_path_evidence", "offer_revision")}
    def status(self, case, expected):
        result = launch.plan(case)
        self.assertEqual(result["status"], expected)
        self.assertFalse(result["external_action_performed"])
        return result
    def test_zero(self):
        self.status({}, "blocked_route")
    def test_personal_account(self):
        self.status({"route_evidence": "personal login"}, "blocked_route")
    def test_no_supply(self):
        c = self.ready(); c.pop("supply_evidence")
        self.status(c, "offer_unverified")
    def test_no_economics(self):
        c = self.ready(); c.pop("economics_evidence")
        self.status(c, "offer_unverified")
    def test_no_order_path(self):
        c = self.ready(); c.pop("order_path_evidence")
        self.status(c, "offer_verified")
    def test_draft(self):
        self.status(self.ready(), "draft_ready")
    def test_stale_approval(self):
        self.status(self.ready() | {"approved_revision": "old", "approval_evidence": "fixture"}, "draft_ready")
    def test_authorized(self):
        c = self.ready()
        self.status(c | {"approved_revision": c["offer_revision"], "approval_evidence": "fixture"}, "ready_to_publish")
    def test_submission_not_verified(self):
        c = self.ready()
        r = self.status(c | {"submitted_revision": c["offer_revision"], "submission_evidence": "fixture"}, "submitted_unverified")
        self.assertIn("do not resubmit", r["next_action"])
    def test_live_but_no_sale(self):
        c = self.ready(); rev = c["offer_revision"]
        self.status(c | {"submitted_revision": rev, "submission_evidence": "fixture", "live_revision": rev,
                         "buyer_view_evidence": "fixture"}, "live_verified")
    def test_invalid(self):
        with self.assertRaises(ValueError):
            launch.plan({"eligibility_evidence": True})
        with self.assertRaises(ValueError):
            launch.plan({"skip_approval": "yes"})

if __name__ == "__main__":
    unittest.main()
