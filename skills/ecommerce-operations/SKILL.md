---
name: ecommerce-operations
description: Help a complete beginner launch a real product offer as quickly as legally possible, ideally within 30 minutes if eligible, then operate commerce safely. Trigger on 开卖, 电商小白, 30分钟电商, zero-to-selling, product listing, or end-to-end online selling.
---

# 30-minute commerce launch and operations

## Outcome and capability tree
The goal is a verified purchasable real product offer, not company paperwork, a draft, a fake order, or guaranteed revenue. A separate long-term goal is sustainable, lawful order fulfillment.
1. Identify the fastest lawful sales route for the user's actual location, goods, accounts and budget.
2. Validate one sellable offer: supply, rights, restrictions, costs, stock, fulfillment and returns.
3. Prepare a truthful product listing, assets, price and sales channel; verify it can actually accept orders.
4. Obtain specific publication authority and verify the resulting buyer-facing live offer, not merely a seller-screen success message.
5. Fulfill, serve customers, reconcile, maintain and improve; delegate registration to `tiktok-shop-onboarding` when necessary.

## First 30 minutes — a target, not a promise
- 0–5: ask only essential questions (operating country, existing merchant accounts, actual available goods or confirmed supplier, spending cap, delivery method). Reuse known facts with consent; no unnecessary ID. Read current official platform eligibility. Pick an eligible existing route or a genuinely permitted low-barrier local marketplace/direct sales path. A personal account is not automatically a merchant account. If every route requires approval, record blocked and prepare the offer offline while waiting.
- 5–10: choose ONE real product of verified supply, excluding regulated or prohibited goods and infringements. Check listing requirements, fees, delivery/returns, and seller responsibility. Do not place supplier orders or promise unavailable stock.
- 10–20: draft listing copy, photos using owned/licensed or accurate authorized product assets, transparent price, fulfillment boundaries, and realistic delivery/return terms. Compute expected unit economics including costs, fees, shipping, expected returns, tax treatment and currency; use unknown where unknown. Do not inflate reviews or invent demand/benefits.
- 20–25: use existing authorized account to inspect readiness and prepare a draft/preview; use WebHelm and supported actions if required. Verify inventory, checkout or the platform's legitimate buyer-contact/order mechanism and lawful payment route. Do not expose sensitive contact/financial data.
- 25–30: ask for specific authorization showing platform, exact offer, price, stock, seller obligations and costs. If approved, perform only that publication; inspect buyer-facing view and order acceptance route independently, without self-buying or making fake orders. If blocked on owner, verification, account, supply or external approval, report true state and next step; timer does not bypass the gate. Never call draft "live" or claim a sale before a genuine paid/accepted order.
- If registration is needed, use the discovered `tiktok-shop-onboarding` Skill for residence/eligibility/premises and current TikTok requirements. Use its private partner inquiry and qualification workflow rather than starting address sourcing from zero for each applicant. Never require new business registration as the universal first step, and do not substitute fictitious premises. Use an eligible other channel in parallel only if legitimately available.

## Deterministic launch plan
Run from this Skill directory:
```sh
python3 scripts/launch.py template
python3 scripts/launch.py plan /path/to/private-case.json
python3 -m unittest discover -s evals -v
```
Use private case files outside Git; evidence references must be truthful, not fabricated. Planner is read-only: it selects next step from explicit verified flags and does not execute platform actions. No implicit approval from elapsed time or generic consent. Recheck relevant facts, permission and identity immediately before actions; a stale or changed offer invalidates prior permission. See `references/operations.md` for state and recurring workflow. Use the user's language and summarize: current state, next action, blockers, remaining time estimate, zero/actual spend.

## Integration and action boundaries
- Discover and load WebHelm for web actions, iPhoneHelm for approved phone UI, WeChat Bro for exact authorized supplier/customer contact, Markcut for creative assets. Prefer official APIs where available and verified, and current platform policies over assumptions. Use existing authorized sessions; respect authentication and biometric requirements. No CAPTCHA, credential extraction or anti-fraud bypass.
- Owner approval is specific to payment, purchasing, initiating external messages without standing scoped consent, personal data upload, signature, registration, payout changes, publishing, refunds and binding promises. Verify sensitive inputs via supported secure UI; never record them in Git. Stop if the action scope changes. No automatic ad spending or fake transactions.
- Never represent publication, fulfillment, payment or receipt as successful without observed evidence. Following a timeout, inspect actual state before any retry. If buyer-facing offer cannot be checked, remain submitted/unverified. No live commerce test without permission.
