# Managed Decision Service

Cloudflare Worker `neo-decision`, bound to `https://api.qili2.com/decision/*`.
Production inference: `POST /decision/v1/decisions`; operational status:
`GET /decision/v1/health`.

The provider's OpenRouter key is available only through the `qili2-shared`
Cloudflare Secrets Store. Clients do not have OpenRouter accounts or API keys.
Jev model/version is pinned by the Worker: `sprite` uses `typesafe/jev-1.14`
and `relay` uses `typesafe/jev-1.13`.

## Authentication and safety

- The registered installation identity is `NEO_API_KEY` (64 lowercase hex
  bytes represented as 64 characters). Neo.app stores it privately under
  `~/.neo/data/identity/api-key` (0600). It is an installation-scoped Neo
  cloud identity, not an OpenRouter key, and must never be bundled or printed.
- `POST /decision/v1/token` requires `Authorization: Bearer <NEO_API_KEY>`
  and `X-Neo-Decision-Scope: sprite|relay`. The Worker validates the SHA-256
  against `DECISION_CLIENTS` and returns an HMAC-authenticated one-hour
  `access_token` bound to that scope and installation.
- `POST /decision/v1/decisions` requires the scoped access token, never the
  installation root key. The worker verifies HMAC, expiry, current registry
  membership and current scope before serving. Removing the registry entry
  immediately revokes outstanding sessions.
- `DECISION_SIGNING_KEY` is a 64-lowercase-hex Worker secret (32 random bytes),
  independent of `NEO_API_KEY` and the provider's OpenRouter key. Replacing it
  expires all outstanding access tokens.
- `DECISION_ALLOW_LEGACY=1` temporarily accepts registered installation keys
  directly at inference solely during migration; delete this secret after all
  clients are updated. It must never be enabled for normal operation.
- The provider model and quota remain independently enforced: 200 decisions
  per installation per day, 1,000 globally. The API does not log prompts or
  provider credentials. New-device registration and billing are still separate
  cloud-platform responsibilities; the Worker does not issue anonymous keys.
- Neo gateway OAuth access tokens are for the user's own MCP gateway and are
  **not** interchangeable with this registered Neo cloud installation identity.
  A future shared Neo account identity service must explicitly bridge them.

Run `node --test decision-service/worker.test.mjs` and deploy only after
installing `DECISION_SIGNING_KEY` as a Worker secret via Wrangler.
