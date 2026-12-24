import importlib.util
import pathlib
import unittest
spec = importlib.util.spec_from_file_location("journey", pathlib.Path(__file__).parents[1] / "scripts/journey.py")
journey = importlib.util.module_from_spec(spec)
spec.loader.exec_module(journey)


class JourneyTests(unittest.TestCase):
    def ready(self, route="new_company"):
        return {s[0]: "fixture:" + s[0] for s in journey.COMPANY + journey.PRODUCT} | {"company_route": route}

    def status(self, case, expected):
        r = journey.plan(case)
        self.assertEqual(r["status"], expected)
        self.assertFalse(r["external_action_performed"])
        return r

    def test_zero(self):
        r = self.status({}, "in_progress")
        self.assertEqual((r["company"]["status"], r["product"]["status"]), ("route_unknown", "supply_needed"))

    def test_no_address_leads_to_vendor(self):
        r = self.status({"company_route": "new_company", "eligibility_evidence": "x"}, "in_progress")
        self.assertEqual(r["company"]["status"], "vendor_needed")

    def test_bank_route_blocks_payment(self):
        c = self.ready(); c.pop("payout_route_evidence"); c.pop("registration_approval_evidence")
        self.assertEqual(self.status(c, "in_progress")["company"]["status"], "payout_route_unknown")

    def test_product_continues_while_registering(self):
        r = self.status({"company_route": "new_company", "eligibility_evidence": "x", "supply_evidence": "x"}, "in_progress")
        self.assertEqual(r["product"]["status"], "compliance_unverified")

    def test_route_skips(self):
        for route in ("existing", "no_company"):
            c = self.ready(route)
            for k in journey.SKIP[route]: c.pop(k)
            self.status(c, "ready_to_sell")
        c = self.ready("existing"); c.pop("licence_evidence")
        self.assertEqual(self.status(c, "in_progress")["company"]["status"], "registering")

    def test_licence_is_not_a_store(self):
        c = self.ready(); c.pop("store_evidence")
        self.assertEqual(self.status(c, "in_progress")["next_action"], "apply for the store and verify approval")

    def test_every_missing_field_blocks(self):
        for k in (s[0] for s in journey.COMPANY + journey.PRODUCT):
            c = self.ready(); c.pop(k)
            self.status(c, "in_progress")

    def test_publish_flow(self):
        c = self.ready(); rev = c["offer_revision"]
        self.status(c, "ready_to_sell")
        self.status(c | {"approved_revision": "old", "approval_evidence": "x"}, "ready_to_sell")
        self.status(c | {"approved_revision": rev, "approval_evidence": "x"}, "ready_to_publish")
        sent = c | {"submitted_revision": rev, "submission_evidence": "x"}
        self.assertIn("do not resubmit", self.status(sent, "submitted_unverified")["next_action"])
        self.status(sent | {"live_revision": rev, "buyer_view_evidence": "x"}, "live_verified")

    def test_invalid(self):
        for bad in ({"eligibility_evidence": True}, {"skip_approval": "yes"}, {"company_route": "fake"}):
            with self.assertRaises(ValueError):
                journey.plan(bad)


if __name__ == "__main__":
    unittest.main()
