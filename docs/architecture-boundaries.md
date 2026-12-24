# Neo Personal and Qili Infrastructure

**Two ownership/auth boundaries; no third Neo infrastructure tier.**
This is an agent routing guide, not a replacement for service-specific contracts.

| Boundary | Owner | What belongs here | Authorization |
| --- | --- | --- | --- |
| **Neo Personal** | `neo` (Rust Harness/CLI), `neox` (Neo.app/Gateway) | Personal MCP, Mobile, Sprite, Orchestrator, Relay integration, WebHelm integration, local Codex/Models, `neo compute` and its GPU Web gateway | **Neo OAuth** for personal remote APIs; local/paired internal credentials remain implementation details, not a cloud identity system |
| **Qili Infrastructure** | `qili-cloud` | Shared Decision/Jev, Commerce, Entitlement, product-facing Models proxy, bounded Neo Setup Worker; separately deployed Workers and provider adapters | Product/installation **`QILI_API_KEY`** where the API supports it; independent Stripe/receipt/webhook/provider credentials stay independent |

**Operational rules**

- Keep private threads, files, Codex profiles, OAuth grants, compute jobs and GPU credentials in Neo Personal. Never forward Neo OAuth credentials to Qili or turn the personal gateway into a shared cloud service.
- Keep shared Workers, Cloudflare deployment configs, product API-key scopes and cloud provider credentials in `qili-cloud`. Service consolidation does **not** merge Worker deployments, routes, databases, billing, or signing protocols.
- `QILI_API_KEY` is not a universal master key. For Decision it names the already-registered key; `NEO_API_KEY` is a temporary client compatibility fallback, **not** an extra identity provider. Do not add registration/enrollment services just to rename a key.
- **Personal Codex development service:** `POST https://my.neo.qili2.com/neo-model/v1/responses` (for the current owner domain). Neo.app authorizes the existing Neo Bearer/OAuth credential and proxies through loopback to the local Rust Models service, which invokes the owner's configured Codex CLI/profile (e.g. `default/gpt-6.1-sol`) or Claude Code CLI/profile (e.g. `claude/opus`). Responses text and SSE are supported; this is **not** Qili's public model API, the WebHelm-backed `/v1/responses`, or Orchestrator Chat. See [Personal Model API](../services/models/README.md).
- **Qili Models:** the scoped OpenRouter product proxy belongs to `qili-cloud/services/models`; its production cutover remains independently gated because ToyAlive still owns existing production `/v1` routes. Do not assume all `api.qili2.com/v1/*` paths have migrated.
- **Neo Compute** remains personal even if its existing Web gateway uses `compute.qili2.com`. Its runtime sources live in `skills/neo-compute`. The bounded Setup HealAgent Worker source is owned by `qili-cloud/services/neo-setup`; its existing setup-only authorization and separate deployment remain unchanged. Retirement requires verified replacement parity.

**Before editing endpoints/auth:** use [Canonical URL contract](service-url-architecture.md), [Personal model contract](../services/models/README.md), `../../qili-cloud/AGENTS.md` and the owning service README. Preserve authenticated production behavior during migration; verify exact routes, issuer, credentials and real E2E before deployment.
