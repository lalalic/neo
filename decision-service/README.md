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

## Owner-authorized device enrollment

Automatic first-run enrollment is deliberately *not anonymous*. The Decision
Worker does not currently implement a shared Neo account sign-in service. An
existing, registered owner installation may be explicitly allowlisted through
its SHA-256 key hash in Worker secret `DECISION_ENROLL_ADMINS`:

```json
{"<sha256 of existing registered owner NEO_API_KEY>":{"owner":"personal","maxDevices":8}}
```

Only allowlisted owners whose keys are still in `DECISION_CLIENTS` may call
`POST /decision/v1/invite`, `POST /decision/v1/devices`, and
`POST /decision/v1/revoke`. Invitation codes are 256-bit, expire after 600
seconds, and are single-use. A device receives a private invitation from an
owner over the existing trusted cluster or during operator-approved setup,
creates a fresh 256-bit private key locally and submits **only its SHA-256** to
`POST /decision/v1/enroll`. The server stores the digest in the existing
`QUOTA` Durable Object; no additional migration is needed. Device count and
invitation rate are limited. Revocation deletes the registry entry immediately,
invalidating both root-key exchanges and already-issued one-hour sessions.

Owner CLI (do not put secret values in command arguments or logs):

```sh
node decision-service/neo-device.mjs issue --label home98 --out ~/.neo/data/identity/home98.invite
# Transfer the private 0600 invitation file over a trusted channel to the
# *target* ~/.neo/data/identity/enrollment.invite before launching Neo.app.
# Alternatively on Node-capable peers:
node decision-service/neo-device.mjs claim --invite-file ~/.neo/data/identity/enrollment.invite
node decision-service/neo-device.mjs devices
node decision-service/neo-device.mjs revoke --label home98
```

Neo.app automatically consumes a valid private `enrollment.invite` on startup
when no identity exists; it retains the private candidate during uncertain
network failures for idempotent retry and configures Relay after enrollment.
No invitation means no remote enrollment and deterministic Relay fallback.
The operator's root identity never leaves its original machine.

This delivers owner-authorized trusted-node enrollment. General new customers
without an existing owner cannot self-register until a shared authenticated
account provider is integrated. Do not accept anonymous registrations.
