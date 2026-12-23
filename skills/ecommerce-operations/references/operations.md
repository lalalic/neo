# Operational runbook

## Route selection
| Situation | Next action |
|---|---|
| Ready compliant seller account and available product | Prepare one live listing |
| No shop but eligible local/direct-sales channel | Check current local/platform eligibility, payment and delivery; choose if lawful and user-approved |
| Existing personal login only | Verify seller capability; do not assume registration |
| All routes require approval/address/KYC | Prepare offline listing; obtain legitimate onboarding using dedicated Skill |
| No actual product/supply, resale rights, or supportable price | Resolve offer first, don't publish |
| Supply or demand claims uncertain | Keep draft and gather evidence |

## Evidence and state
Use a private structured case per offer. Each non-empty evidence string is a human/agent-attested reference to a current observation, not independent verification by the planner. Include source and timestamps in private evidence; never include credentials, ID images or payment numbers here. Missing evidence is false. Approval must match the immutable offer revision; reprice, switch platform, stock/terms changes require a new revision and approval. Use the actual buyer-facing listing confirmation and legal order method; when unavailable, record submitted_unverified. A buyer contacting the seller is not necessarily an order; a listing is not a sale.

## After launch
- Inventory and pricing: reconcile stock and cost before accepting orders, avoid overselling; calculate contribution = net collected revenue minus item, marketplace/payment fees, fulfillment, expected returns, ads and applicable taxes. Compare after actual transactions; don't guarantee profits.
- Order desk: check actual paid/confirmed orders, allocate stock, package/ship within promised terms, add tracking only when real, verify delivery; don't use fake tracking. Ask before spending or accepting obligations beyond approved policy.
- Customer support: use approved channels, truthful updates, privacy-minimal context, platform-compliant returns/refunds. Escalate disputes, safety issues, consequential promises and new refund amounts.
- Reconciliation: verify payments, disbursements, returns, refunds, fees and tax records; never count gross listings as revenue or draft orders as paid. Check jurisdiction-specific regulatory and tax obligations with current official sources/expertise.
- Growth: review actual metrics, identify listing/fulfillment bottlenecks; draft new assets and experiments. Publish, launch ads and expand spend only with scoped authorization. No manufactured ratings, spam or manipulated engagement.
- Maintenance: record verified deadlines, address renewal, account health and seller obligations; use automation only when requested, explicit scope and frequency. No persistent customer monitoring by default.

## Capability evals
Cases: ready seller → offer; personal login → eligibility; incomplete supply → validate; unprofitable/unknown offer → review; draft without approval → approval; changed offer revision → new approval; submitted without buyer verification → verify; verified buyer-facing offer → live (not sold); genuine paid order and delivery → fulfillment/reconciliation. Negative: fabricated evidence, policy-restricted goods, duplicate submission after timeout, invented tracking, bundled address fees, unauthorized ads. The deterministic test suite covers readiness transitions only; model behavior and platform live integration require separate authorized evaluation.
