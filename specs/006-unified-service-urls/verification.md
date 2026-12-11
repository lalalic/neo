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
