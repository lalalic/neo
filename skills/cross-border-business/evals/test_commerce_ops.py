"""Exercise the installed-style command, not just internal functions. All inputs synthetic."""
import copy
import json
import os
from pathlib import Path
import sqlite3
import subprocess
import sys
import tempfile
import unittest

SKILL = Path(__file__).resolve().parents[1]
RUN = SKILL / "scripts" / "commerce_ops.py"


class Operations(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self.tmp.cleanup)
        self.home = Path(self.tmp.name).resolve()
        self.env = dict(os.environ, HOME=str(self.home), PYTHONDONTWRITEBYTECODE="1")
        self.path = self.home / ".neo" / "private" / "commerce-ops" / "trial.sqlite3"

    def cli(self, *args, records=None, success=True, case="trial"):
        payload = records if isinstance(records, str) else json.dumps(records)
        x = subprocess.run([sys.executable, str(RUN), "--case", case, *args], input=payload, text=True,
                           capture_output=True, env=self.env)
        self.assertEqual(x.returncode, 0 if success else 2, x.stderr)
        return x.stdout if success else x.stderr

    def snap(self, *args, records):
        return json.loads(self.cli("record", *args, records=records))

    def report(self, day="2026-12-28"):
        return json.loads(self.cli("report", "--as-of", day, "--json"))

    @staticmethod
    def row(kind, key, data, day="2026-12-28"):
        return dict(kind=kind, day=day, market="SG", channel="test-channel", key=key,
                    source="synthetic-fixture", data=data)

    def metrics(self, counts, day="2026-12-28", key="pack-v1", **more):
        return self.row("metrics", key, dict(status="seller_observed", counts=counts, **more), day)

    def test_empty_read_does_not_create(self):
        self.assertFalse(self.report()["streams"])
        self.assertFalse(self.path.parent.exists())

    def test_idempotency_atomicity_and_explicit_audited_correction(self):
        r = self.metrics({"visits": 2})
        original = self.snap(records=[r])
        self.assertEqual(original["inserted"], 1)
        self.assertEqual(self.snap(records=[r])["unchanged"], 1)
        change = self.metrics({"visits": 3})
        self.cli("record", records=[self.metrics({"carts": 1}, key="not-written"), change], success=False)
        actual = self.report()["streams"][0]["metrics"]
        self.assertNotIn("not-written", actual)
        self.assertEqual(actual["pack-v1"]["totals"]["visits"]["known_sum"], 2)
        self.assertEqual(self.snap("--replaces", original["sha256"][0], records=[change])["corrected"], 1)
        with sqlite3.connect(str(self.path)) as con:
            old, new = con.execute("SELECT original,replacement FROM corrections").fetchone()
            self.assertEqual(json.loads(old)["data"]["counts"]["visits"], 2)
            self.assertEqual(json.loads(new)["data"]["counts"]["visits"], 3)
        self.cli("record", "--replaces", original["sha256"][0], records=[self.metrics({"visits": 4})], success=False)

    def test_unavailable_zero_thin_data_and_cross_day_pairing(self):
        unavailable = self.row("metrics", "pack-v1", dict(status="unavailable", counts={}), "2026-12-24")
        self.snap(records=[unavailable, self.metrics({"visits": 20}, "2026-12-25"),
                           self.metrics({"paid_orders": 1}, "2026-12-26"),
                           self.metrics({"visits": 5, "paid_orders": 0}, "2026-12-27")])
        r = self.report()["streams"][0]
        v = r["metrics"]["pack-v1"]
        self.assertEqual(v["totals"]["visits"], {"total": None, "known_sum": 25, "days": 2})
        self.assertEqual(v["totals"]["delivered"]["known_sum"], None)
        self.assertEqual((v["paired_days"], v["paid_orders_per_visit"]), (1, 0))
        self.assertTrue(any("样本不足" in x for x in r["next_checks"]))

    def test_complete_week_currency_separate_recommendation_no_side_effect(self):
        rows = [self.metrics({"visits": 20, "paid_orders": 0}, f"2026-12-{i}",
                             money=dict(currency="SGD" if i != 25 else "USD", paid_gmv=0, ad_spend=1))
                for i in range(22, 29)]
        rows += [self.metrics({"paid_orders": 8}, "2026-12-21"), self.metrics({"paid_orders": 9}, "2026-12-29")]
        self.snap(records=rows)
        out = self.report()
        self.assertFalse(out["external_writes"])
        r = out["streams"][0]
        v = r["metrics"]["pack-v1"]
        self.assertEqual(v["totals"]["paid_orders"], dict(total=0, known_sum=0, days=7))
        self.assertEqual(v["money_by_currency"]["SGD"]["ad_spend"], dict(total=None, known_sum=6, days=6))
        self.assertEqual(v["money_by_currency"]["USD"]["ad_spend"]["known_sum"], 1)
        self.assertTrue(any("100次商品访问" in x for x in r["next_checks"]))
        self.assertEqual(r["gates"]["store"]["status"], "unknown")

    def test_economics_no_guess_missing_cost_vs_explicit_zero(self):
        base = dict(currency="SGD", basis="scenario", net_selling_price=690, costs=dict(goods=220, pack=10,
                    origin=30, freight=260, fees=45, returns=25, tax_fx=0, ads=0))
        incomplete = copy.deepcopy(base)
        del incomplete["costs"]["freight"]
        self.snap(records=[self.row("economics", "pack-v1", incomplete), self.row("economics", "pack-v2", base)])
        r = self.report()["streams"][0]
        self.assertIsNone(r["economics"]["pack-v1"]["unit_contribution_minor"])
        self.assertEqual(r["economics"]["pack-v2"]["unit_contribution_minor"], 100)
        self.assertTrue(any("pack-v2" in x and "不进入放量" in x for x in r["next_checks"]))

    def test_gate_asof_and_experiment_evidence(self):
        g = self.row("readiness", "store", dict(status="blocked", next_step="verify"), "2026-12-20")
        later = dict(g, day="2026-12-29", data=dict(status="observed", next_step="verify again"))
        e = self.row("experiment", "pack-v1", dict(decision="hold", reason="small sample",
                     evidence=["synthetic-fixture"], next_step="collect more"))
        self.snap(records=[g, later, e])
        self.assertEqual(self.report()["streams"][0]["gates"]["store"]["status"], "blocked")
        self.assertEqual(self.report("2026-12-29")["streams"][0]["gates"]["store"]["status"], "observed")
        self.assertIn("collect more", self.cli("report", "--as-of", "2026-12-28"))

    def test_historical_only_metric_stream_stays_visible_without_counting_stale_data(self):
        self.snap(records=[self.metrics({"paid_orders": 35, "visits": 450}, "2026-10-02")])
        s = self.report()["streams"][0]
        self.assertEqual((s["market"], s["channel"]), ("SG", "test-channel"))
        self.assertEqual(s["metrics"], {})
        self.assertTrue(any("缺店铺数据" in x for x in s["next_checks"]))
        self.assertIn("销售、转化均未知", self.cli("report", "--as-of", "2026-12-28"))
        self.assertFalse(self.report("2026-10-01")["streams"])

    def test_comparable_week_change_only_with_full_coverage(self):
        old = [self.metrics({"visits": 10, "paid_orders": 1}, f"2026-12-{i}") for i in range(15, 22)]
        new = [self.metrics({"visits": 20, "paid_orders": 4}, f"2026-12-{i}") for i in range(22, 29)]
        self.snap(records=old[:-1] + new)
        item = self.report()["streams"][0]["metrics"]["pack-v1"]
        self.assertEqual(item["wow_count_change"], {})
        self.assertIsNone(item["wow_orders_per_visit_percentage_points"])
        self.snap(records=old[-1:])
        item = self.report()["streams"][0]["metrics"]["pack-v1"]
        self.assertEqual(item["wow_count_change"], {"visits": 70, "paid_orders": 21})
        self.assertAlmostEqual(item["wow_orders_per_visit_percentage_points"], 10)

    def test_private_and_no_traversal(self):
        self.snap(records=[self.metrics({"visits": 0})])
        self.assertEqual(self.path.stat().st_mode & 0o777, 0o600)
        self.assertEqual(self.path.parent.stat().st_mode & 0o777, 0o700)
        self.cli("report", "--as-of", "2026-12-28", case="../x", success=False)
        self.path.chmod(0o644)
        self.cli("record", records=[self.metrics({"visits": 0})], success=False)
        self.path.unlink()
        outside = self.home / "other"
        self.path.symlink_to(outside)
        self.cli("record", records=[self.metrics({"visits": 0})], success=False)
        self.assertFalse(outside.exists())

    def test_invalid_records_fail_without_writing(self):
        bad = [self.metrics({"visits": False}), self.metrics({"paid_orders": -1}), self.metrics({}),
               self.row("metrics", "x", dict(status="unavailable", counts={"visits": 0})),
               self.metrics({"made_up_field": 1}), self.metrics({"visits": 0}, "2026-02-30"),
               self.row("experiment", "x", dict(decision="test", reason="hi", next_step="a", evidence=[]))]
        for row in bad:
            self.cli("record", records=[row], success=False)
        self.cli("record", records='[{"kind":"metrics","kind":"research"}]', success=False)
        self.assertFalse(self.path.exists())

    def test_public_baseline_via_cli(self):
        batch = json.loads((SKILL / "examples" / "market-baseline-2026-12-28.json").read_text())
        self.assertTrue(all(r["kind"] == "research" and r["source"].startswith("https://") for r in batch))
        self.assertEqual(self.snap(records=batch)["inserted"], len(batch))
        s = self.report()["streams"]
        self.assertEqual({r["market"] for r in s}, {"CN", "SG"})
        self.assertTrue(all(not r["metrics"] and not r["economics"] for r in s))
        self.assertIn("¥29.99", self.cli("report", "--as-of", "2026-12-28"))


if __name__ == "__main__":
    unittest.main()
