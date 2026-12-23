#!/usr/bin/env python3
"""Read-only launch readiness planner, not a publishing or payment integration."""
import argparse
import json
from pathlib import Path

FIELDS = ("route_evidence", "eligibility_evidence", "supply_evidence",
          "compliance_evidence", "economics_evidence", "fulfillment_evidence",
          "draft_evidence", "order_path_evidence", "offer_revision",
          "approved_revision", "approval_evidence", "submitted_revision",
          "submission_evidence", "live_revision", "buyer_view_evidence")

def template():
    return dict.fromkeys(FIELDS, "")

def plan(case):
    if not isinstance(case, dict) or any(k not in FIELDS for k in case):
        raise ValueError("Unknown case fields")
    if any(not isinstance(v, str) for v in case.values()):
        raise ValueError("Evidence fields must be strings")
    c = template() | {k: v.strip() for k, v in case.items()}
    def result(status, action, minutes, missing=()):
        return {"status": status, "next_action": action,
                "target_minutes_remaining": minutes, "missing": list(missing),
                "external_action_performed": False}
    def missing(*keys):
        return [k for k in keys if not c[k]]
    m = missing("route_evidence", "eligibility_evidence")
    if m:
        return result("blocked_route", "verify lawful sales route or onboarding", None, m)
    m = missing("supply_evidence", "compliance_evidence", "economics_evidence", "fulfillment_evidence")
    if m:
        return result("offer_unverified", "validate one real product", 25, m)
    m = missing("draft_evidence", "order_path_evidence", "offer_revision")
    if m:
        return result("offer_verified", "prepare listing and verify order route", 20, m)
    rev = c["offer_revision"]
    if c["submitted_revision"] == rev and c["submission_evidence"]:
        if c["live_revision"] == rev and c["buyer_view_evidence"]:
            return result("live_verified", "operate orders; no sale implied", 0)
        return result("submitted_unverified", "inspect buyer-facing listing; do not resubmit", None)
    if c["approved_revision"] != rev or not c["approval_evidence"]:
        return result("draft_ready", "request specific publication approval", None)
    return result("ready_to_publish", "recheck approval and publish once via authorized channel", 5)

def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("command", choices=["template", "plan"])
    p.add_argument("case", nargs="?")
    a = p.parse_args()
    if a.command == "template":
        if a.case:
            p.error("template takes no case")
        out = template()
    else:
        if not a.case:
            p.error("plan requires case file")
        try:
            out = plan(json.loads(Path(a.case).read_text()))
        except (OSError, ValueError) as ex:
            p.error(str(ex))
    print(json.dumps(out, indent=2, ensure_ascii=False))

if __name__ == "__main__":
    main()
