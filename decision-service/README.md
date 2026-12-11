# Managed Decision Service

Cloudflare Worker `neo-decision`, bound to `https://api.qili2.com/decision/*`.
Production inference: `POST /decision/v1/decisions`; operational status:
`GET /decision/v1/health`.

The provider's OpenRouter key is available only through the `qili2-shared`
Cloudflare Secrets Store. Clients do not have OpenRouter accounts or API keys.
Jev model/version is pinned by the Worker: `sprite` uses `typesafe/jev-1.14`
and `relay` uses `typesafe/jev-1.13`.

## Authentication and safety

- `Authorization: Bearer <64-lowercase-hex-installation-token>` and
  `X-Neo-Decision-Scope: sprite|relay` are required; no anonymous inference.
- Worker secret `DECISION_CLIENTS` maps **SHA-256 of the installation token**
  to `{"id":"unique-installation-id","scopes":["sprite","relay"]}`.
  Issue tokens through an authenticated enrollment process; never ship a
  shared token in app distributions or store plaintext tokens in source.
- Neo Master keeps its token locally at `~/.neo/data/decision/service.token`
  (mode 0600). Neo.app supplies its token path to a local Relay config.
- Worker independently restricts scopes, request size, question shape,
  candidate choices, model selection, response candidate IDs, quota and timeout.
- Initial global quota: 1,000 calls/day; per registered client: 200 calls/day.
  Credits/top-up integration and production-grade enrollment are not yet built.
- No user text, other secrets or provider response internals should be logged.

Test with `node --test decision-service/worker.test.mjs` and check a Wrangler
`deploy --dry-run --config decision-service/wrangler.json` before releasing.
