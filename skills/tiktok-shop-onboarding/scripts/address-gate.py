#!/usr/bin/env python3
"""Pure eligibility comparison; evidence flags are attestations, not independent verification."""
import argparse
import json
from pathlib import Path

GATES = ("authority_verified", "legal_use_document_verified", "entity_activity_eligible",
         "remote_confirmed", "independent_hosting_confirmed", "mail_inspections_confirmed",
         "renewal_exit_terms_confirmed", "current_written_quote_verified")

def evaluate(offer, budget, mode="address_only", require_payout_route=False):
    if not isinstance(offer, dict):
        raise ValueError("offer must be an object")
    if type(budget) is not int or budget < 0:
        raise ValueError("budget must be nonnegative integer CNY")
    if mode not in ("address_only", "full_service"):
        raise ValueError("invalid service mode")
    gates = GATES if mode == "address_only" else tuple(
        g for g in GATES if g != "independent_hosting_confirmed"
    ) + ("registration_service_scope_confirmed", "no_unapproved_mandatory_addons")
    if require_payout_route:
        gates += ("bank_opening_route_verified", "platform_account_compatibility_verified")
    fees = ("first_year_total_cny", "renewal_year_total_cny")
    missing = []
    rejected = []
    for fee in fees:
        value = offer.get(fee)
        if value is None:
            missing.append(fee)
        elif type(value) is not int or value < 0:
            raise ValueError("invalid fee: " + fee)
        elif value > budget:
            rejected.append(fee)
    for gate in gates:
        value = offer.get(gate)
        if value is False:
            rejected.append(gate)
        elif value is None:
            missing.append(gate)
        elif value is not True:
            raise ValueError("gate must be true, false or null: " + gate)
        elif not isinstance(offer.get(gate + "_evidence"), str) or not offer[gate + "_evidence"].strip():
            missing.append(gate + "_evidence")
    return {"status": "rejected" if rejected else "pending" if missing else "qualified",
            "rejected": rejected, "missing": missing, "budget_cny": budget,
            "contract_authorized": False, "mode": mode,
            "payout_route_required": require_payout_route}

def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("offer")
    parser.add_argument("--budget-cny", type=int, required=True)
    parser.add_argument("--mode", choices=["address_only", "full_service"], default="address_only")
    parser.add_argument("--require-payout-route", action="store_true", help="Require separate evidence of an executable bank/account route and platform compatibility before paying for registration")
    args = parser.parse_args()
    try:
        print(json.dumps(evaluate(json.loads(Path(args.offer).read_text()), args.budget_cny, args.mode, args.require_payout_route), ensure_ascii=False, indent=2))
    except (ValueError, OSError) as e:
        parser.error(str(e))

if __name__ == "__main__":
    main()
