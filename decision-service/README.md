# Managed Decision Service — transitional Neo source

The canonical Qili cloud-owned source is now
`~/Workspace/qili-cloud/services/decision/`. This Neo copy remains for
verified rollback while the existing production Durable Object quota prevents
a successful real `relay` and `sprite` inference E2E. Do not deploy from both
repositories, remove the original copy or rotate keys until the separate live
cutover and three-node parity gate passes.


Cloudflare Worker `neo-decision`, bound to `https://api.qili2.com/decision/*`.
Production inference: `POST /decision/v1/decisions`; operational status:
`GET /decision/v1/health`.

The provider's OpenRouter key is available only through the `qili2-shared`
Cloudflare Secrets Store. Clients do not have OpenRouter accounts or API keys.
Jev model/version is pinned by the Worker: `sprite` uses `typesafe/jev-1.14`
and `relay` uses `typesafe/jev-1.13`.

## Authentication and safety

- `Authorization: Bearer <QILI_API_KEY>` and
  `X-Neo-Decision-Scope: sprite|relay` are required; no anonymous inference.
- Worker secret `DECISION_CLIENTS` maps **SHA-256 of the installation token**
  to `{"id":"unique-installation-id","scopes":["sprite","relay"]}`.
  Authorize installation key hashes through the existing operator-controlled secret; never ship a
  shared token in app distributions or store plaintext tokens in source.
- Neo Master keeps its installation key locally at `~/.neo/data/identity/api-key`
  (mode 0600). Neo.app supplies its token path to a local Relay config.
- Worker independently restricts scopes, request size, question shape,
  candidate choices, model selection, response candidate IDs, quota and timeout.
- Initial global quota: 1,000 calls/day; per registered client: 200 calls/day.
  Credits/top-up integration and production-grade enrollment are not yet built.
- No user text, other secrets or provider response internals should be logged.

Test with `node --test decision-service/worker.test.mjs` and check a Wrangler
`deploy --dry-run --config decision-service/wrangler.json` before releasing.

## Simplified Neo Key contract

The registered Neo installation key is used directly to call
`POST /decision/v1/decisions`. No `/token`, invitation, session cache, or
Decision-owned device registration exists. The Worker matches its SHA-256
against the existing `DECISION_CLIENTS` configuration and applies its existing
per-client quota and `sprite`/`relay` scope checks. Neo.app/Sprite and Relay
prefer `QILI_API_KEY`, accept a temporary read-only `NEO_API_KEY` client
fallback, or read the private
`~/.neo/data/identity/api-key` (0600); no Key is committed to repositories.
Standalone Relay uses deterministic routing when no managed configuration
exists. Deleting an allowed hash from `DECISION_CLIENTS` revokes that key.
This rollback deliberately preserves the existing three node identities.
