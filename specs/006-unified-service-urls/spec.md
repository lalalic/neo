# Service URL Architecture — Specification
Status: approved scope, implementation in progress (2026-12-11)
Owner: Neo service architecture. No Relay Job.
Canonical architecture: [../../docs/service-url-architecture.md](../../docs/service-url-architecture.md)

## Goal
Separate public product websites, owner-operated personal Neo MCP, and multi-application shared Cloudflare services under stable branded HTTPS endpoints. Perform a direct URL cutover; no permanent compatibility redirects, alias domains or legacy route maintenance.

## User stories / acceptance
1. **Public websites (P1)** — `neo.qili2.com` shows Neo website and `webhelm.qili2.com` shows WebHelm website. Neither exposes Neo Master personal `/mcp`, OAuth, dashboard, /agent, files, Relay or chat APIs. A public site, /setup and two explicitly allowlisted public bootstrap documents remain accessible.
2. **Personal Neo (P1)** — `my.neo.qili2.com` is the single authenticated gateway for MCP, OAuth, dashboard, file sharing, Relay, orchestrator and mobile. Discovery, OAuth challenge, issuer, audience, token validation and connector setup consistently use that exact origin. Reject unauthenticated calls, do not expose a second unprotected origin. Exact authentication and real remote MCP calls pass.
3. **Shared models (P1)** — `api.qili2.com/v1/*` and `api.qili2.com/neo-setup/v1/*` keep current service behavior. Neo setup HealAgent runs only with setup lease; shared OpenRouter key never reaches client. Existing security boundaries and financial safeguards unchanged or improved.
4. **Shared commerce (P1)** — `api.qili2.com/commerce/v2/*`, `/commerce/v3/apps/*`, and appropriately scoped `/commerce/admin/v2/*` route to the *same* production Commerce Cloud Worker, D1 and R2. Stripe webhook signature, checkout success/cancel, receipt signature, all stored image URLs and CORS work. WebHelm calls new URL for ads, credits, sponsor, stats, feedback and image moderation. Never create a live charge for a test.
5. **Entitlements (P2)** — `api.qili2.com/entitlement/v1/*` routes the existing entitlement logic without exposing Stripe keys; preserve exact `GET /entitlement/v1/entitlement` semantics and checkout /success path as required. No production payment side effects for tests.
6. **Cutover (P1)** — all known clients and public instructions changed; old URLs need no compatibility, but production must not be disabled *before* the new customer-facing path and Stripe webhook configurations are proven. Rollback must not lose paid orders or revoke credentials unexpectedly.

## Non-goals
No single merged Worker, no migration of D1/R2/Stripe assets, no new user data in Cloud, no new MCP tools, no reopening retired names, no cloud authentication bypass. No new billing charges.

## Security & deployment
- Neo.app is the sole native OAuth/MCP gateway, Cloudflare edges proxy transport only.
- Preserve exact HTTP method, path, query, headers/body and streaming/SSE. Never trust unauthenticated X-Forwarded-* impersonation.
- Stripe webhook must be updated in Stripe to new *exact* canonical path and verified with signed test event before old path is retired.
- OAuth resource/issuer metadata and already granted tokens must be audited before claiming successful migration; direct cutover may require client reauthorization.
- Nested `my.neo.qili2.com` needs real Cloudflare certificate and DNS; verify TLS before switching canonical issuer. Do not assume wildcard certificate covers nested subdomain.
- Production Cloudflare changes and native app settings require verified readback and targeted E2E for each service; keep deploy rollbacks ready.
