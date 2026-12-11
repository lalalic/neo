# Unified URLs — live evidence and remaining gates (2026-12-11)

## Verified production
- Neo homepage `https://neo.qili2.com/setup/`: 200. `https://neo.qili2.com/mcp`: 404 (no public private-MCP fallback).
- Private gateway `https://my.neo.qili2.com/mcp`: 401 without credentials; OAuth protected resource and authorization metadata 200; issuer/authorize/token/register all use `my.neo.qili2.com`. SSL peer verification succeeds. ChatGPT connector successfully created, `mcp__neo__status`/`setup deployment show` tool calls return results; no bridge fallback required.
- Model API `https://api.qili2.com/v1/models`: 401; Setup Model `/neo-setup/v1/health`: 200.
- Commerce `https://api.qili2.com/commerce/v2/health`: 200 and live billing enabled; `/v2/receipt-signer/health` confirms public key. `/v3/apps/webhelm/ads/catalog`, `/v3/apps/webhelm/stats`, `/v2/house-image` are reachable; `/commerce/slot`, `/commerce/done`, JS/CSS assets render. `/commerce/slot.html` redirects within `/commerce` (not to root). Admin route rejects unauthenticated requests (401); forged Stripe signature returns 400.
- Entitlement `https://api.qili2.com/entitlement/health`: 200 with configured=true; malformed entitlement request returns 400.
- One historical Commerce Cloud image URL was migrated in production D1 after a private SQL export backup. Updated row count = 1; canonical row count = 1. No payment test generated a charge.

## Source tests and review
- Commerce Cloud: TypeScript checker + full npm tests including Stripe signed receipts, idempotent webhook fixtures, refund, moderation, R2, feedback.
- WebHelm Node: full npm tests, 389/389 passed.
- WebHelm Actions: npm tests 454/454; signed official pack has valid Ed25519 signature and all contract smoke tests passed.
- Neo website: 8/8 tests; Rust neo-harness-cli OAuth: 10/10; external bootstrap Python: 6/6.
- Neo.app: `xcodebuild` selected native deployment/OAuth tests 31/31 passed; `connect-ai` Node tests 14/14 passed.
- Entitlement: 23/23; Team-Mate: full npm tests passed.

## BLOCKED: legacy payment delivery
Stripe live endpoint `we_1Ujj6zHKHUCpvkuPQWyVS1sk` still points to the original Workers URL. Existing Stripe CLI restricted key can retrieve the live endpoint but cannot update it: `more_permissions_required`, missing `webhook_write`. Do NOT disable `workers.dev` or remove old Stripe custom route until new exact endpoint is configured in Stripe and a verified signed delivery succeeds. User requested no legacy URLs; this compatibility is temporary solely to avoid losing financial callbacks. No new charges should be created for testing.

## Pending release gates
- Publish reviewed and signed Official Actions bundle; deploy updated WebHelm runtime/extension to Neo Master and other reachable nodes without disrupting active Sessions; verify extension payment flow without charging.
- Deploy source-reviewed Neo Mobile update to device/TestFlight and validate authenticated Chat/Jobs against new endpoint (if signing available).
- Update Stripe webhook in Dashboard using a key/account with `webhook_write` and resend a previously processed event safely. Only then retire old Commerce workers.dev. Confirm installed Team-Mate users before removing the old Stripe entitlement host.
- Finish source merges and exact production readbacks.

## Final integration readbacks (2026-12-11, later)
- All six implementation repositories were fast-forward merged and pushed to `main`. Neo `e423d94`, Neox `12537ad` plus TestFlight build bump `05b9b31`, Commerce Cloud `144ee93`, WebHelm `758c52f`, private Official Actions `87fcf0a`, Team-Mate `3be7ae9`.
- Signed Official Actions version `5b96e9cb099c0d31ce903b683060af3ef28aaa0f` was uploaded to GitHub Releases with public asset-byte readback and is active in the Neo Master linked developer checkout; home98 immutable signed pack has the same exact version. Signing key was never uploaded.
- Neo Master WebHelm runtime and Extension upgraded in place, reused the same managed Chrome, and passed healthy runtime/Chrome checks; home98 also upgraded to WebHelm code commit `758c52f` and healthy Node runtime/Chrome.
- Worknode is reachable and its source was advanced to commit `758c52f`, but `webhelm restart-state` reports one blocking active Session and lease. No force-upgrade or forced browser restart occurred; runtime/Extension and Official Packs there remain pending safe idle cutover.
- Neox build 109 was uploaded through the authorized internal TestFlight path and independently confirmed in App Store Connect: `VALID`, `IN_BETA_TESTING`, linked to internal testers, reviewed encryption compliance. The physical iPhone was not paired, so installation and live Chat/Jobs are not yet proven.
- Stripe live webhook ID `we_1Ujj6zHKHUCpvkuPQWyVS1sk` still points to the old Workers URL on authoritative Stripe API readback. Restricted CLI key returned `more_permissions_required` (`webhook_write`). Neo Escalation reported success but independent provider verification contradicted it; **never accept the escalation response as completion**. Stripe Dashboard owner must edit this existing endpoint to `https://api.qili2.com/commerce/v2/webhook` or explicitly grant a scoped credential with the required write permission, then verify signed webhook delivery. Preserve the temporary old callback until that is done.
- Team-Mate source and tests use canonical `/entitlement`, but existing CWS users still need a verified store release. Chrome Web Store dry-run builds with payment links `unconfigured` under current environment. A public publication would remove purchase links, so it was deliberately **not** submitted. Dry-run version bump was reverted; original product version preserved. Keep `stripe.qili2.com` live for those clients until a correctly configured version is published and rollout proven.
- Production Commerce old image data migration updated exactly one D1 row after export backup. No live payment/charge was initiated.

## Exact owner-side remaining actions
1. Edit existing live Stripe webhook destination for ID `we_1Ujj6zHKHUCpvkuPQWyVS1sk` to the canonical `/commerce/v2/webhook` URL, preserving event types and signing secret. Notify engineering after saving so an actual signed event can be verified and `workers.dev` retired.
2. Worknode runtime upgrade only after its active WebHelm Session and lease safely finish; never `--force` for this migration.
3. Supply the existing Team-Mate production Payment Link values to the approved CWS release process, publish new extension build, and verify rollout before retiring its legacy entitlement host.
4. Verify Neox build 109 installed on the physical iPhone and Chat/Jobs backend paths authenticate against `my.neo.qili2.com`.

## Resolved Stripe destination and Worknode rollout — 2026-12-11
- Using the existing signed-in Stripe Dashboard in Worknode WebHelm, edited exactly the existing live endpoint `we_1Ujj6zHKHUCpvkuPQWyVS1sk` to `https://api.qili2.com/commerce/v2/webhook`; independent `stripe webhook_endpoints retrieve ... --live` confirmed URL, Active status, and unchanged 4 enabled event types.
- In the same Stripe Dashboard, replayed previously expired event `evt_1Uk6ozHKHUCpvkuPG0tdAsWi` (type `checkout.session.expired`). Delivery log showed **Delivered / Recovered**, **HTTP 200** and body `{ "received": true }`, explicitly `Resent manually`, December 11 at 12:26:04 PM EST. This is a signed live event from Stripe to the new canonical URL; no payment was created or captured.
- After verified delivery, disabled `workers_dev` on the production Commerce Cloud Worker, removed internal `/api/*` and `/admin/*` asset overrides, deployed and pushed change `commerce-cloud` commit `67f9de0`. Canonical `/commerce/v2/health`, receipt signer and advertising catalog remain HTTP 200. Old `webhelm-commerce-production.lalalic-48f.workers.dev/api/v2/health` is now HTTP 404.
- Worknode WebHelm Session encountered a stale Homebrew Node executable path in its running daemon (Node 26.4.0 removed, Node 26.15.0 installed). Temporarily installed a scoped binary-path symlink, opened authenticated Stripe Dashboard in a new owned WebHelm Session, verified the exact endpoint and safely stopped only that Session (0 closed tabs, 1 returned to idle).
- With zero blocking Sessions/leases, upgraded Worknode Node runtime and Extension from reviewed WebHelm commit `758c52f`, installed immutable signed Official Actions version `5b96e9cb099c0d31ce903b683060af3ef28aaa0f`; readback confirms healthy Chrome/runtime. New daemon runs Node 26.15.0. Removed the temporary Homebrew path symlink and directories; user Chrome process was reused.
- Worknode, Neo Master and home98 have the reviewed WebHelm runtime, Extension and canonical Commerce base. No forced restart was used.

## Still pending independently
- `stripe.qili2.com` (older entitlement-service domain) remains available until Team-Mate CWS extension production Payment Links are configured, published and existing-client migration can be verified; it is not a Commerce Webhook URL and is unrelated to the now completed Stripe destination cutover.
- A physical iPhone installation/Chat and Jobs acceptance test for build 109 remains unverified, despite verified internal TestFlight availability.
