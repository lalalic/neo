import copy
import importlib.util
import pathlib
import unittest

spec = importlib.util.spec_from_file_location("playbook", pathlib.Path(__file__).parents[1] / "scripts/playbook.py")
pb = importlib.util.module_from_spec(spec)
spec.loader.exec_module(pb)


class PlaybookTests(unittest.TestCase):
    def setUp(self):
        self.sea = pb.load("tiktok-shop-sea")

    def test_listed(self):
        self.assertIn("tiktok-shop-sea", [p.stem for p in pb.ROOT.glob("*.json")])

    def test_empty_progress(self):
        r = pb.status(self.sea, {})
        self.assertEqual(r["done"], 0)
        self.assertIn("market", r["ready_for_agent"])
        self.assertIn("profile", r["ready_for_user"])
        self.assertFalse(r["external_action_performed"])
        bank = next(s for s in r["steps"] if s["id"] == "bank")
        self.assertEqual((bank["state"], bank["waiting_on"]), ("waiting", ["licence"]))

    def test_blocked_licence_keeps_product_track_moving(self):
        r = pb.status(self.sea, {"market": {"state": "done", "evidence": "doc"},
                                 "licence": {"state": "blocked", "blocker": "registrar review"}})
        self.assertEqual([b["id"] for b in r["blocked"]], ["licence"])
        self.assertIn("selection", r["ready_for_agent"])

    def test_done_needs_evidence(self):
        with self.assertRaises(ValueError):
            pb.status(self.sea, {"market": {"state": "done"}})

    def test_unknown_step_rejected(self):
        with self.assertRaises(ValueError):
            pb.status(self.sea, {"nope": {"state": "doing"}})

    def test_cycle_rejected(self):
        bad = copy.deepcopy(self.sea)
        bad["steps"][0]["needs"] = ["review"]
        with self.assertRaises(ValueError):
            pb.validate(bad)

    def test_user_gates_listed(self):
        gates = pb.status(self.sea, {})["user_gates_left"]
        for g in ("final submit", "face check", "publish"):
            self.assertIn(g, gates)


if __name__ == "__main__":
    unittest.main()
