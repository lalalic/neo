# Implementation Plan — Unified Service URLs
Source: [spec.md](spec.md) | [canonical contract](../../docs/service-url-architecture.md)
Execution: isolated `hotfix/service-url-20261211` worktree per repo; no Relay Job. Direct final cutover, no legacy route maintenance.

## Architecture lens
- Neo.app keeps native-owned OAuth, MCP, device permissions, tunneling and the *only* personal auth gateway. No new Core RPC/MCP surface.
- Existing Cloudflare Workers remain separate; routing is an edge concern. No additional services or duplicate model inference.
- URL is a deployment boundary, not durable business identity. Preserve D1 order IDs, wallet IDs, campaign IDs, idempotency keys and receipt signing bytes.
- Streaming HTTP, JSON-RPC and OAuth grants must be E2E verified; HTTP 200 alone is not completion.
- No public browser/platform identity leaked to Model/Commerce APIs. Keep native setup and borrowed WebHelm session protection.

## Phase 0 — Baseline & audit
Inspect all existing Worker deploy configs, Cloudflare routes and DNS, native deployment settings and live tunnel, Stripe webhook URL, every consumer and bundled action. Record pre-cutover statuses and rollback versions. Verify Stripe key/account and provider ownership without printing secrets. Discover currently active clients before revoking legacy issuer.

## Phase 1 — Spec and tests
Write this feature spec, plan, tests and global AGENTS.md pointer. Add negative tests: website cannot reach MCP, unauthorized personal gateway, no cross-route leakage, CORS, webhook invalid signature, untrusted inputs, nested TLS. Merge spec only after consistency check.

## Phase 2 — Shared Commerce
Use a path-normalization adapter for `/commerce/v2`, `/commerce/v3` and `/commerce/admin/v2`, keeping internal `/api/v2`, `/api/v3`, `/admin/v2` semantics. Update generated checkout, R2/ads image URLs, and static result pages. Add Cloudflare route `api.qili2.com/commerce/*`. Unit and live tests; reconfigure Stripe webhook and verify signed delivery before disabling workers.dev.

## Phase 3 — WebHelm and bundle callers
Update consumer base, health/catalog/topup, sponsor, stats, R2 image URL and feedback; update signed official Action source if it calls old URL, separately sign/release. Run Node tests, extension real Session/E2E without charging. Roll out to Master, Worknode and home98 individually, report offline/incompatible nodes.

## Phase 4 — Personal Neo
Provision `my.neo.qili2.com` with real DNS+TLS before changing Neo.app publicHostname. Update homepage Worker so only public website and bootstrap assets remain on neo, private gateway on my. Update native config, OAuth resource/issuer and client bootstrap/connector and app references; keep tunnel connector owned by Neo.app. Validate real MCP, OAuth discovery, token issue+tools/list, dashboard, orchestrator and mobile. Watch existing grants; direct cutover might require renewed consent.

## Phase 5 — Entitlement and consistency
Route `/entitlement/v1/*` to existing Stripe Entitlement Worker without altering upstream Stripe access. Update clients and result URLs as needed. Check general model /v1 and neo-setup endpoints remain unchanged. Search all repos for obsolete URLs and verify no hidden production dependencies.

## Deployment / rollback / review
For each phase: implement → independent code/security review → unit/integration tests → safe deploy → observable live probes → fix/retest. Keep immutable previous Worker deployment IDs and native config backups; rollback quickly on failure. Never test Stripe with a real charge. Remove old routes only after new webhook is confirmed.
