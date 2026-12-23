import importlib.util
from pathlib import Path
import unittest

spec = importlib.util.spec_from_file_location("gate", Path(__file__).parents[1] / "scripts/address-gate.py")
gate = importlib.util.module_from_spec(spec)
spec.loader.exec_module(gate)

class AddressGate(unittest.TestCase):
    def complete(self):
        offer = {"first_year_total_cny": 200, "renewal_year_total_cny": 250}
        for g in gate.GATES:
            offer[g] = True
            offer[g + "_evidence"] = "test fixture"
        return offer
    def test_qualified(self):
        r = gate.evaluate(self.complete(), 300)
        self.assertEqual(r["status"], "qualified")
        self.assertFalse(r["contract_authorized"])
    def test_free_with_unknown_renewal(self):
        self.assertEqual(gate.evaluate({"first_year_total_cny": 0}, 300)["status"], "pending")
    def test_over_budget(self):
        self.assertEqual(gate.evaluate(self.complete() | {"renewal_year_total_cny": 301}, 300)["status"], "rejected")
    def test_bundle(self):
        self.assertEqual(gate.evaluate(self.complete() | {"independent_hosting_confirmed": False}, 300)["status"], "rejected")
    def test_remote_denied(self):
        self.assertEqual(gate.evaluate(self.complete() | {"remote_confirmed": False}, 300)["status"], "rejected")
    def test_claim_not_evidence(self):
        c = self.complete(); del c["authority_verified_evidence"]
        self.assertEqual(gate.evaluate(c, 300)["status"], "pending")
    def test_no_boolean_fees(self):
        with self.assertRaises(ValueError):
            gate.evaluate({"first_year_total_cny": False}, 300)
