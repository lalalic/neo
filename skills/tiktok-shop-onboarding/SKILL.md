---
name: tiktok-shop-onboarding
description: Assist an overseas Chinese applicant with compliant mainland sole-proprietor registration and TikTok Shop Southeast Asia cross-border onboarding, using WebHelm and iPhoneHelm with human approval gates.
---

# TikTok Shop Southeast Asia onboarding

## Trigger and outcome
Use for China individual-business registration → Southeast Asia TikTok Shop onboarding, including an applicant overseas with no mainland business premises. Deliver a verified status and next lawful action, never imply issuance or shop approval without official confirmation.

## Workflow
1. **Eligibility first.** Read `references/policy-checks.md`; check official registration jurisdiction, hukou/residence, legal premises, and the platform's current entity eligibility. Do not assume Guangzhou/Shenzhen or a cheap virtual address is available. Record sources and checked dates. If actual habitual residence differs from hukou, use the actual residence rule; never substitute a convenient address. If no lawful premises or registration jurisdiction is established, stop registration and investigate alternatives (including eligible mainland or Hong Kong entities). Do not create a store solely to manufacture premises proof. Taobao personal onboarding requires a genuine mainland business address even before a license; overseas addresses are rejected. Stop if absent.
2. **Read-only reconnaissance.** Load the discovered `webhelm` Skill; use an existing authorized profile and a caller-owned Session to inspect official government and TikTok seller portals. Run `WEBHELM_PROFILE=AUTHORIZED_PROFILE scripts/probe-portals.sh` from this Skill directory; status 2 means one or more portals were blocked/unverified. Close every owned Session. Never scrape or store identity documents in logs, Git, public `.tmp`, screenshots or browser automation output.
3. **Registration preparation.** Compare self-service vs legitimate entrusted agent, written scope, real lawful address rights, annual renewal, invoices, refunds and identity protection. Produce draft registration details for user review. No invented online store or falsified premises. The individual must personally consent to any identity verification or electronic signature.
4. **iPhone identity steps.** Load `iphone-helm` only when a phone UI action is necessary; first run read-only readiness and use approved iPhone 17. Never bypass facial verification or anti-fraud checks. Require explicit approval for external writes.
5. **Submission gate.** Before any government filing, personal ID upload, contractual acceptance, payment, shop submission or payout-account binding, show destination, data, consequences and cost and obtain specific user authorization. Do not interpret a general request to 'run through' as approval for these irreversible steps.
6. **License verification.** Verify registration details via official channels and retain only minimal redacted metadata in a private user-approved location. Check current TikTok license-age and entry requirements rather than assuming 14 days.
7. **Seller onboarding.** Verify official TikTok Shop cross-border policy, market/category restrictions, deposits, fees, bank account and shipping/returns eligibility. Inspect registration via WebHelm, prepare fields, then separately approve final submission.
8. **Ongoing obligations.** Prepare a calendar of annual business reports, tax filing requirements and possible Canadian resident reporting. Tax frequency and zero filings must be confirmed for the registered entity, tax status and province; don't hardcode universal deadlines.
9. **Verify.** Record actual official acknowledgements, IDs in redacted form, dates and unresolved blockers. Report `not_started`, `prepared`, `submitted`, `approved` separately. Run fixture tests before live actions.

## Integrations and boundaries
- WebHelm: browser observation and approved form actions; follow `webhelm` Session lifecycle and official Actions.
- iPhoneHelm: approved phone UI and identity flow, not remote identity impersonation.
- Neo Shell: orchestrate checks and private state; never store credentials in Skill or repository.
- Evidence: source URL, observed timestamp, redacted status, and manual approval reference. No private documents in public paths.
