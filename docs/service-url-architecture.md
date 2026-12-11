# Neo URL Architecture — Canonical Service Contract

This is the one authoritative URL naming and migration contract for Neo and WebHelm. Read before changing DNS, tunnel ingress, Cloudflare Workers, personal Gateway, OAuth, Stripe, WebHelm service endpoints, model APIs or bootstrap documents. The migration tasks are in [specs/006-unified-service-urls](../specs/006-unified-service-urls/).

## Public surface
| Category | Canonical public HTTPS URL | Owner | Notes |
| --- | --- | --- | --- |
| Neo public website | `https://neo.qili2.com/` | Neo homepage Worker | Only static homepage, /setup and published bootstrap docs |
| WebHelm public website | `https://webhelm.qili2.com/` | WebHelm website | Product-only |
| Personal Neo Gateway | `https://my.neo.qili2.com/` | Neo.app via existing Neo tunnel | Single authenticated personal origin |
| Personal MCP | `https://my.neo.qili2.com/mcp` | Neo.app | OAuth-protected Streamable HTTP |
| Personal MCP REST | `https://my.neo.qili2.com/mcp/rest/*` | Neo.app | Existing tokenized GET adapter |
| Personal Bootstrap | `https://my.neo.qili2.com/xchat/bootstrap` | Neo.app | Authorization required |
| Personal dashboard + agent | `https://my.neo.qili2.com/dashboard/`, `/agent`, `/relay/api/*`, `/orchestrator-chat/*` | Neo.app | Existing gateway auth and path restrictions |
| Personal OAuth | `https://my.neo.qili2.com/authorize`, `/token`, `/token/renew`, `/register`, `/revoke`, `/.well-known/*` | Neo.app | Auth issuer/resource bound to *personal* origin |
| Public model proxy | `https://api.qili2.com/v1/*` | Existing model proxy Worker | Retain existing API-key auth |
| Setup HealAgent | `https://api.qili2.com/neo-setup/v1/*` | neo-setup-model Worker | Server-owned prompts, setup leases |
| Shared Commerce | `https://api.qili2.com/commerce/v2/*`, `/commerce/v3/apps/*`, `/commerce/admin/v2/*` | commerce-cloud Worker | Same Stripe/D1/R2; no /api/ prefix under /commerce |
| Shared entitlement | `https://api.qili2.com/entitlement/v1/*` | stripe-entitlement Worker | Auth and read-only Stripe entitlement |
| Internal origin | `neo-origin.qili2.com` | Existing `neoy` tunnel connector | Never advertised as personal/public API |

## Core rules
1. **Website is not a personal API.** Do not proxy non-static routes on `neo.qili2.com`; no fallback personal endpoint.
2. **One owner-operated personal Gateway.** Do not put owner-only credentials, tokens, OAuth or private data in shared Cloudflare Commerce/Model Workers. Personal gateway remains OAuth/auth authoritative.
3. **One shared API domain.** Cloudflare route specificity keeps `/v1/*`, `/neo-setup/*`, `/commerce/*`, `/entitlement/*` independently deployable. Never change existing `/v1` or `/neo-setup` schemas merely for naming.
4. **No legacy URLs.** Update consumers, public docs, Stripe webhook and OAuth clients; do not retain permanent old aliases or redirects. Do not tear down live billing before authoritative webhook and receipt verification.
5. **Stripe invariants.** Reuse exact production Stripe account, D1 database, receipt signer, webhook secret and R2 assets. An unauthenticated health check is not a successful paid E2E. Use signed fixture tests, then real noncharging checkout path tests.
6. **Image moderation** remains a private Commerce workflow, not an open unauthenticated LLM endpoint. Shared OpenRouter key remains in Cloudflare Secrets Store `qili2-shared`.
7. **TLS + identity.** Verify DNS, TLS SAN, Cloudflare rules, exact OAuth discovery issuer, Bearer protected resource, genuine MCP tools/list, and mobile/client handoff. Nested domains require explicit certificate validation.
8. **Rollback** rolls back deploy/route/issuer as a unit and verifies auth and payment functions. Preserve live user Sessions, D1, R2, wallet state and browser data.
9. **Delivery** requires repeated implement → review → test → fix until actual deployed behavior matches design. Do not assert live completion from unit tests alone.

## Ownership / consumers
- `neo`: central contract, homepage Worker, Setup Model, entitlement Worker, shared bootstrap references, CLI origin.
- `neox`: native Neo.app deployment, MCP/OAuth, remote AI connector, setup heal agent, iOS.
- `commerce-cloud`: production Commerce API, Stripe checkout/webhook, R2 image URLs.
- `webhelm` and `webhelm-actions`: commerce clients, ads, wallets, stats, feedback; each signed official bundle requires validation.
- Cloudflare DNS/TLS/Workers routing, Stripe Dashboard endpoint config: operational changes, not a new local service.

## Acceptance and status
See the feature [spec](../specs/006-unified-service-urls/spec.md), [plan](../specs/006-unified-service-urls/plan.md) and [tasks](../specs/006-unified-service-urls/tasks.md). Treat unverified DNS, OAuth or billing as **pending**; do not silently claim cutover.
