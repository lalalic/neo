import importlib.util
from pathlib import Path
import unittest

spec = importlib.util.spec_from_file_location("gate", Path(__file__).parents[1] / "scripts/vendor-gate.py")
gate = importlib.util.module_from_spec(spec)
spec.loader.exec_module(gate)

class VendorGate(unittest.TestCase):
    @staticmethod
    def address(offer, budget, **kw):
        return gate.evaluate(offer, budget, "address_only", **kw)
    def complete(self):
        offer = {"first_year_total_cny": 200, "renewal_year_total_cny": 250}
        for g in gate.GATES:
            offer[g] = True
            offer[g + "_evidence"] = "test fixture"
        return offer
    def test_qualified(self):
        r = self.address(self.complete(), 300)
        self.assertEqual(r["status"], "qualified")
        self.assertFalse(r["contract_authorized"])
    def test_free_with_unknown_renewal(self):
        self.assertEqual(self.address({"first_year_total_cny": 0}, 300)["status"], "pending")
    def test_over_budget(self):
        self.assertEqual(self.address(self.complete() | {"renewal_year_total_cny": 301}, 300)["status"], "rejected")
    def test_bundle(self):
        self.assertEqual(self.address(self.complete() | {"independent_hosting_confirmed": False}, 300)["status"], "rejected")
    def test_remote_denied(self):
        self.assertEqual(self.address(self.complete() | {"remote_confirmed": False}, 300)["status"], "rejected")
    def test_claim_not_evidence(self):
        c = self.complete(); del c["authority_verified_evidence"]
        self.assertEqual(self.address(c, 300)["status"], "pending")
    def test_no_boolean_fees(self):
        with self.assertRaises(ValueError):
            self.address({"first_year_total_cny": False}, 300)

    def test_full_service(self):
        c = self.complete(); c["independent_hosting_confirmed"] = False
        for g in ("registration_service_scope_confirmed", "no_unapproved_mandatory_addons"):
            c[g] = True; c[g + "_evidence"] = "fixture"
        self.assertEqual(gate.evaluate(c, 300)["status"], "qualified")
        self.assertEqual(self.address(c, 300)["status"], "rejected")
        c["no_unapproved_mandatory_addons"] = False
        self.assertEqual(gate.evaluate(c, 300)["status"], "rejected")

    def test_payout_route_blocks_registration_spend(self):
        c = self.complete()
        self.assertEqual(self.address(c, 300, require_payout_route=True)["status"], "pending")
        c["bank_opening_route_verified"] = False
        self.assertEqual(self.address(c, 300, require_payout_route=True)["status"], "rejected")
        c["bank_opening_route_verified"] = True
        c["bank_opening_route_verified_evidence"] = "fixture: branch, documents, remote eligibility, fees"
        c["platform_account_compatibility_verified"] = True
        c["platform_account_compatibility_verified_evidence"] = "fixture: exact legal account holder and permitted payout"
        self.assertEqual(self.address(c, 300, require_payout_route=True)["status"], "qualified")
        self.assertFalse(self.address(c, 300, require_payout_route=True)["contract_authorized"])

    def test_separate_renewal_budget(self):
        c = self.complete() | {"first_year_total_cny": 3000, "renewal_year_total_cny": 5000}
        self.assertEqual(self.address(c, 6000, renewal_budget=4000)["rejected"], ["renewal_year_total_cny"])
        self.assertEqual(self.address(c, 3000, renewal_budget=5000)["status"], "qualified")

if __name__ == "__main__":
    unittest.main()
