#!/usr/bin/env python3
"""Read-only journey planner: what to do next, from nothing to a product ready to sell."""
import argparse
import json
from pathlib import Path

ROUTES = ("existing", "new_company", "no_company")
# (field, status while missing, next action)
COMPANY = (
    ("eligibility_evidence", "route_unverified", "check platform and entity rules for this person"),
    ("vendor_quote_evidence", "vendor_needed", "find vendors and get itemised written quotes"),
    ("payout_route_evidence", "payout_route_unknown", "confirm the bank route before paying for registration"),
    ("vendor_gate_evidence", "vendor_unqualified", "score the quote with vendor-gate.py"),
    ("registration_approval_evidence", "approval_needed", "ask the user to approve vendor, price and terms"),
    ("licence_evidence", "registering", "track registration and verify the licence officially"),
    ("payout_account_evidence", "payout_needed", "open the matching payout account"),
    ("store_evidence", "store_needed", "apply for the store and verify approval"),
)
SKIP = {
    "new_company": set(),
    "existing": {"vendor_quote_evidence", "payout_route_evidence", "vendor_gate_evidence",
                 "registration_approval_evidence"},
    "no_company": {"vendor_quote_evidence", "payout_route_evidence", "vendor_gate_evidence",
                   "registration_approval_evidence", "licence_evidence"},
}
PRODUCT = (
    ("supply_evidence", "supply_needed", "pick one product and confirm real supply"),
    ("compliance_evidence", "compliance_unverified", "check category, rights and market rules"),
    ("economics_evidence", "costing_needed", "work out full unit economics"),
    ("fulfillment_evidence", "fulfilment_needed", "confirm shipping, dispatch time and returns"),
    ("draft_evidence", "listing_needed", "draft the listing"),
    ("offer_revision", "revision_needed", "give the drafted offer a revision id"),
)
PUBLISH = ("approved_revision", "approval_evidence", "submitted_revision", "submission_evidence",
           "live_revision", "buyer_view_evidence")
FIELDS = ("company_route",) + tuple(s[0] for s in COMPANY + PRODUCT) + PUBLISH


def template():
    return dict.fromkeys(FIELDS, "")


def track(c, steps, skip=()):
    missing = [s for s in steps if s[0] not in skip and not c[s[0]]]
    if not missing:
        return {"status": "ready", "next_action": None, "missing": []}
    return {"status": missing[0][1], "next_action": missing[0][2], "missing": [s[0] for s in missing]}


def plan(case):
    if not isinstance(case, dict) or any(k not in FIELDS for k in case):
        raise ValueError("Unknown case fields")
    if any(not isinstance(v, str) for v in case.values()):
        raise ValueError("Evidence fields must be strings")
    c = template() | {k: v.strip() for k, v in case.items()}
    route = c["company_route"]
    if route and route not in ROUTES:
        raise ValueError("company_route must be one of " + ", ".join(ROUTES))
    company = track(c, COMPANY, SKIP[route]) if route else {
        "status": "route_unknown", "next_action": "run intake and choose a company route",
        "missing": ["company_route"]}
    product = track(c, PRODUCT)
    rev = c["offer_revision"]

    def result(status, action):
        return {"status": status, "next_action": action, "company": company, "product": product,
                "external_action_performed": False}
    # An existing submission outranks everything: never publish the same offer twice.
    if rev and c["submitted_revision"] == rev and c["submission_evidence"]:
        if c["live_revision"] == rev and c["buyer_view_evidence"]:
            return result("live_verified", "operate orders; no sale implied")
        return result("submitted_unverified", "inspect buyer-facing listing; do not resubmit")
    if company["status"] != "ready" or product["status"] != "ready":
        return result("in_progress", "advance both tracks" if company["next_action"] and product["next_action"]
                      else company["next_action"] or product["next_action"])
    if c["approved_revision"] != rev or not c["approval_evidence"]:
        return result("ready_to_sell", "ask the user to approve publishing this exact offer")
    return result("ready_to_publish", "recheck approval and publish once via authorized channel")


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
            out = plan(json.loads(Path(a.case).read_text(encoding="utf-8")))
        except (OSError, ValueError) as ex:
            p.error(str(ex))
    print(json.dumps(out, indent=2, ensure_ascii=False))


if __name__ == "__main__":
    main()
