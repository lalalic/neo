---
name: tiktok-shop-onboarding
description: Assist overseas applicants with lawful low-cost mainland business registration, independent address hosting, recurring provider cooperation and TikTok Shop Southeast Asia onboarding using WebHelm, iPhoneHelm and WeChat Bro with human approval gates.
---

# TikTok Shop Southeast Asia onboarding

## Trigger and outcome
Use for mainland individual-business or single-shareholder LLC registration → Southeast Asia TikTok Shop onboarding, including an applicant overseas with no mainland business premises. Deliver a verified status and next lawful action, never imply issuance or shop approval without official confirmation.

## Capability tree
- Determine entity, actual residence, jurisdiction and platform eligibility.
- Source and validate independent address hosting within the user budget; negotiate sustainable cooperation without obligations.
- Prepare and verify remote registration, identity/signature, payout and store steps with individual approval gates.
- Maintain compliant renewals, tax and annual reporting; preserve verifiable evidence and unresolved blockers.

## Registration fast path
Before any registration UI, use `references/registration-fast-path.md` to reuse a private verified direct-operator pool, confirm the user's legal entity route, and compare independent written hosting offers with `python3 scripts/address-gate.py /private/offer.json --budget-cny BUDGET`. Use `--mode full_service` for explicitly selected agent registration packages with complete itemized quote; distinguish total mandatory first/renewal costs from the address-only limit, and ask for the user's total budget if not known. For TikTok Shop SEA before any registration spend, pass `--require-payout-route` with independently documented identity/remote bank onboarding and platform account compatibility. A qualified result is evidence readiness only, not permission to contract or guaranteed registration. Move blocked users to legitimate alternative sales-channel preparation in `ecommerce-operations`.

## Partner discovery and written quotes
Use `references/partner-inquiries.md` for real marketplace conversations, private quote records and durable follow-up. The Taobao adapter opens only exact merchant chats through WebHelm, checks the visible recipient, fences a send before clicking, and verifies the resulting message. Do not treat a contacted merchant or a reply as a qualified partner. WeChat is a follow-up channel only after verifying the business contact. If the merchant declines, stop contacting it. Reuse verified providers where applicable; check each applicant's legal eligibility and live fees separately.

## Workflow
1. **Eligibility first.** Read `references/policy-checks.md`; check official registration jurisdiction, hukou/residence, legal premises, and the platform's current entity eligibility. Do not assume Guangzhou/Shenzhen or a cheap virtual address is available. Record sources and checked dates. If actual habitual residence differs from hukou, use the actual residence rule; never substitute a convenient address. If no lawful premises or registration jurisdiction is established, stop registration and investigate alternatives (including eligible mainland or Hong Kong entities). Do not create a store solely to manufacture premises proof. Taobao personal onboarding requires a genuine mainland business address even before a license; overseas addresses are rejected. Stop if absent.
2. **Read-only reconnaissance.** Load the discovered `webhelm` Skill; use an existing authorized profile and a caller-owned Session to inspect official government and TikTok seller portals. Run `WEBHELM_PROFILE=AUTHORIZED_PROFILE scripts/probe-portals.sh` from this Skill directory; status 2 means one or more portals were blocked/unverified. Close every owned Session. Never scrape or store identity documents in logs, Git, public `.tmp`, screenshots or browser automation output.
3. **Low-cost address acquisition and registration preparation.** Read `references/address-hosting.md`. Search actual authorized concentrated-registration parks and business secretary operators nationally before paid agents; exclude family addresses when requested. Treat an annual budget (e.g. CNY 300) as a hard cap on hosting costs; require explicit written first-year and renewal quotes including all fees, lawful address rights, official eligibility, independent purchase and remote signing. Reject mandatory accounting or unapproved add-ons and uncertain prices; allow expressly selected, itemized assisted registration as an alternative route; no automatic spending. Compare self-service vs legitimate entrusted agent, written scope, annual renewal, invoices, refunds and identity protection. Establish long-term cooperation only by approved nonbinding inquiries; never promise minimum volumes, exclusivity, fees, or contracts without new explicit approval. Produce draft registration details for user review. No invented online store or falsified premises. The individual must personally consent to any identity verification or electronic signature.
4. **iPhone identity steps.** Load `iphone-helm` only when a phone UI action is necessary; first run read-only readiness and use approved iPhone 17. Never bypass facial verification or anti-fraud checks. Require explicit approval for external writes.
5. **Submission gate.** Before any government filing, personal ID upload, contractual acceptance, payment, shop submission or payout-account binding, show destination, data, consequences and cost and obtain specific user authorization. Do not interpret a general request to 'run through' as approval for these irreversible steps.
6. **License verification.** Verify registration details via official channels and retain only minimal redacted metadata in a private user-approved location. Check current TikTok license-age and entry requirements rather than assuming 14 days.
7. **Seller onboarding.** Verify official TikTok Shop cross-border policy, market/category restrictions, deposits, fees, bank account and shipping/returns eligibility. Inspect registration via WebHelm, prepare fields, then separately approve final submission.
8. **Ongoing obligations.** Prepare a calendar of annual business reports, tax filing requirements and possible Canadian resident reporting. Tax frequency and zero filings must be confirmed for the registered entity, tax status and province; don't hardcode universal deadlines.
9. **Verify.** Record actual official acknowledgements, IDs in redacted form, dates and unresolved blockers. Report `not_started`, `prepared`, `submitted`, `approved` separately. Run fixture tests before live actions.

## Integrations and boundaries
- On explicit Design Mode request, follow the human-input/parallel-progress section of `references/registration-fast-path.md`; hand off only the specific required human step and continue other lawful read-only probes, verify live state before resuming.
- WebHelm: browser observation and approved form actions; follow `webhelm` Session lifecycle and official Actions.
- iPhoneHelm: approved phone UI and identity flow, not remote identity impersonation.
- WeChat Bro: use a running authorized account for an explicitly approved business inquiry to an exact existing verified contact; if the contact is missing, use supported iPhone UI or ask owner to add it. Do not guess identity, bypass search or enable a persistent watch without authorization. Use an approved public email or marketplace message fallback.
- Neo Shell: orchestrate checks and private state; never store credentials or private conversation metadata in Skill or repository.
- Evidence: source URL, observed timestamp, redacted status, and manual approval reference. No private documents in public paths.
