# Neo common model API (`models.qili2.com`)

This is a **generic model transport**, not a Neo Project or a ToyAlive service.
Model `neo` receives the caller's complete API input but forwards **only its latest
user message** to a stateful ChatGPT Thread through WebHelm. Codex system,
developer, permissions, Skills, escalation text and previous messages are not
resent to ChatGPT. The latest user message supplies the task; connected Neo
MCP tools remain available to ChatGPT. Codex tool calls are not forwarded.

## Neo Personal Model API (local Codex and Claude development)

`POST https://<personal-domain>/neo-model/v1/responses` is **separate** from
`/v1/responses` (the WebHelm ChatGPT adapter) and from `/orchestrator-chat`.
Neo.app exposes this single exact path through each owner's **existing Personal
Tunnel**, verifies the **existing Neo Bearer token**, and injects the internal
Models service credential over loopback. No second tunnel, API-key registry,
OAuth provider or separate executable is required.

A Codex `profile/model` string is mandatory, for example `default/gpt-6.1-sol`
or `openrouter/deepseek/deepseek-v4`. The profile must exist as the user's
`~/.codex/config.toml` (default) or `~/.codex/<profile>.config.toml`.
The adapter executes via that user's installed Codex CLI and its configured
provider/authentication, not an independently managed Neo model registry.
Named Codex profiles are applied as **model-routing thread configuration**,
not a CLI `-p` flag: `codex app-server` does not accept that flag. Only
model provider, provider definitions, reasoning and service-tier options are
forwarded. Profile MCP/Skills/approval overrides are deliberately ignored.

**Claude profiles** use the same endpoint through the user's installed Claude
Code CLI (`~/.local/bin/claude`, or `NEO_CLAUDE_BIN`):

- `claude/<model>`: the default profile, e.g. `claude/opus` or
  `claude/claude-sonnet-5-6`. It needs a signed-in CLI, not a settings file.
- `claude-<name>/<model>`: `~/.claude/<name>.settings.json`, for another API
  key, gateway or cloud provider. `claude` and `claude-*` are reserved names
  and never resolve to a Codex profile.

Only `effortLevel`, `apiKeyHelper` and provider `env` entries (`ANTHROPIC_*`,
`CLAUDE_CODE_USE_*`, `AWS_*`, Vertex) are applied from a Claude profile. Each
turn runs with `--safe-mode` and no tools, MCP servers, hooks, skills or
CLAUDE.md. Neo never reads Claude sign-in credentials. A Claude subscription
sign-in is for the owner's own use; anything serving other users needs an API
key profile. See Anthropic's
[credential rules](https://code.claude.com/docs/en/legal-and-compliance).

The endpoint supports **Responses text only**, both ordinary and `stream:true` SSE,
plus optional `previous_response_id` to resume the same Codex Thread or Claude session.
Thread mappings remain in memory for one hour and are lost on restart;
there is no GET/status, Chat Completions, image, tool-calling or external
model provider management API. Unsupported request parameters fail explicitly.
A Codex child is isolated from the persistent Orchestrator conversation,
created in a temporary working directory, using a read-only sandbox,
`approvalPolicy=never`, disabled skill loading and no project instructions.
These are defense-in-depth controls, **not a guarantee that an agent's tools
cannot read sensitive files**. Only use Neo owner-authorized credentials with
trusted development services, never embed the bearer in browser/client bundles.

```sh
curl -sS "https://<personal-domain>/neo-model/v1/responses" \
  -H "Authorization: Bearer $NEO_AUTH_TOKEN" \
  -H 'Content-Type: application/json' \
  -d '{"model":"default/gpt-6.1-sol","input":"Hello","stream":false}'
```

The same Personal base URL also accepts the owner-only model alias `neo/dots` at the gateway. It uses preassigned native Dots seats, asynchronous submit/poll/cancel and a separate private result store. It does not start Codex or change the public catalog. See [Dots workspace and Personal Model API](../../docs/dots-and-model-api.md) for the supported contract.

Local tools on the owner node need no bearer: `neo model create < request.json` sends the same body over loopback. See [the local entry](../../docs/dots-and-model-api.md).

For a released product, switch the configured URL and credentials to an
appropriate production model service such as `https://api.qili2.com/v1`.
Do not assume the same model aliases or model behavior exist at both providers.

## Endpoints

- `GET /v1/models` lists `neo` using the standard OpenAI `data` format.
  `GET /v1/models?client_version=0.165.0` serves the Codex Models catalog
  (`models: [{slug, display_name, ...}]`) with neutral base instructions.
  Codex expects that richer schema for its model picker and configuration;
  it is distinct from the public OpenAI model-list format. No separate
  `/models` route is required with a provider base URL ending in `/v1`.
- `POST /v1/responses` supports Responses text and bounded base64 PNG/JPEG/WebP images.
  With `stream:true` it returns Responses SSE; otherwise it returns a 202
  `in_progress` response ID. `GET /v1/responses/<id>` returns the process-local status
  and actual result while retained, never a fabricated completion.
- `POST /v1/chat/completions` accepts an OpenAI-style message list and returns
  a Chat Completion (streaming or non-streaming).
- Existing `/api/v2/rodin`, `/api/v2/status`, `/api/v2/download` and
  `/api/v2/rodin/assets/<id>` capabilities are proxied to a separately running
  provider adapter on **loopback**. This preserves model catalog and API
  ownership without importing ToyAlive Agent logic. Older response IDs are
  also forwarded to that provider for in-flight request compatibility.

## Neo Mobile Orchestrator adapter (separate from generic `/v1`)

The same running Models service also exposes authenticated
`/orchestrator-chat/*` REST/SSE routes to the existing Neo.app/Core HTTPS
facade. The phone uses its **already paired Master bearer**; it does not need
an independent Chat Gateway provider, new public listener, or a second
credential. Orchestrator Chat uses a resident local Codex app-server with one persistent
`localCodexThreadId` for both Mac Sprite and Neo Mobile. Existing historical
WebHelm Project/thread metadata remains archival and is never consulted for
new Orchestrator turns.

- `POST /orchestrator-chat/messages`: durable 202 receipt only; client supplies
  stable `requestId` and matching `Idempotency-Key`. Duplicate acceptance
  does not resend an uncertain ChatGPT turn.
- `POST /orchestrator-chat/attachments`: bounded staged chunks before message
  acceptance; never continue uploading after a request is durably accepted.
- `GET /orchestrator-chat/pending[?requestId=...]`: reconcile accepted requests,
  completed/un-ACKed responses and the event cursor, including lost 202s.
- `GET /orchestrator-chat/events?cursor=N`: status SSE with monotonic IDs;
  cursor expiration returns 409, which requires `/pending` reconciliation.
- `POST /orchestrator-chat/ack`: after the phone persists a terminal reply,
  ACK the stable delivery ID and scrub retained operational text/files.
- `GET /orchestrator-chat/health`: redacted readiness and queue counters.

The resident Codex app-server signals **native** `item/completed` and
`turn/completed` events. Orchestrator validates one structured
`neo.orchestrator.reply.v1` JSON envelope after the completed native turn,
then stores the result in its durable queue and emits its own authenticated
`/orchestrator-chat/events` SSE status. Each originating client delivers and
ACKs only its own response. **No Events Bus `reply.text`, `reply.completed`,
`reply.failed`, five-minute progress-publish cadence, WebHelm submission,
`enforcement_context`, or private `/v1` response identity applies to the
local Codex Orchestrator.** The independent generic WebHelm `/v1` transport
retains its complete Events Bus reply contract and tests. Routine completed
chat uses in-app delivery; APNs is reserved for attention, failures and owner
actions. The permanent display transcript belongs to Neo Mobile, not Models.

See [the current Orchestrator contract](../../docs/models-orchestrator.md)
and [the generic Model CLI release gate](MVP_GATE.md). Verified phone
Send/receive and relaunch recovery do not substitute for a separate real
URL-based browser handoff or this generic model gate.

## Stateful ChatGPT Thread contract

One client conversation corresponds to one persistent ChatGPT Thread:

1. First model request -> WebHelm `new-thread`; save verified `thread_id`.
2. Subsequent request -> `new-turn` with the **same** `thread_id`.
3. Only submit the new message(s). ChatGPT already retains conversation history.
4. Each WebHelm turn has a **task** (`message`: only the latest user message)
   and an optional **enforcement_context** (the reply-event contract from
   `TOP_INSTRUCTIONS.md` plus the current `response_id`). The generic WebHelm
   transport wraps enforcement_context in `<top-instructions>...</top-instructions>`
   and presents it before the task.
   No other Codex messages, history or tools are forwarded. ChatGPT retains its history in the persistent browser Thread. Only the latest user message's images
   are materialized as attachments. WebHelm handles long prompt transport.
5. ChatGPT calls the **existing Events Bus** MCP `publish` tool with source
   `reply/models/<response_id>`. `reply.text` carries `{seq,text}` and streams
   a `response.output_text.delta`; it never ends the Turn. A **separate**
   `reply.completed` closes the request with `response.completed` and SSE closure.
   **Generic model execution must publish real progress or partial results as
   `reply.text` at least every 5 minutes**, even during long tool work. No
   heartbeat is required; legacy `reply.heartbeat` remains wire-compatible
   and does not substitute for text. The client owns its stream idle timeout;
   Models has no independent reply inactivity deadline. An explicit
   `reply.failed` with `{error}` ends in `response.failed`. The Models listener
   validates the ID and sequence and updates the in-memory response.
   No model reply routes to Neo Mobile. See the canonical
   [channel developer contract](../../docs/reply-protocol.md).
6. WebHelm owns browser submission and state observation. While waiting for
   an Events Bus terminal reply, Models calls `get_thread_state` every 120
   seconds: running/rate-limit/unexpected wait; completed sends the existing
   reminder; timeout sends `continue`; maximum sends a new thread a tool-agnostic
   previous-conversation URL handoff prompt, preserving response ID, next
   sequence and enforcement context. Models commits the verified successor
   receipt to the existing Session, preserving client identity and Project.
   Generic WebHelm model callers share this policy; local Codex Orchestrator
   does not use it. Recovery rechecks replies
   and mapping and reserves the Session during side effects. Uncertain
   submissions are never blindly replayed. Only Events Bus terminal events
   complete a response; there is no independent reply inactivity deadline.
   Disconnected clients may reattach to the same retained user item.

**Codex Thread identity and resume.** The Codex HTTP Responses client sends its
stable UUID as `thread-id` (or legacy `thread_id`). This ID is the primary,
exact match to the persisted Gateway Session `codexThreadId`, whose `threadId`
contains the verified ChatGPT Thread ID. The identity mapping is kept on disk in
`~/.local/share/neo/model-gateway/sessions/` and survives Gateway restarts.
`codex resume <UUID>` sends the same Codex identity and continues the same
ChatGPT Thread, including when the request contains only the latest user turn.
Codex's `session-id`/`session_id` header can represent cache affinity rather
than stable conversation identity; never use it for routing without `thread-id`.

Managed Relay `codex exec resume` supplies an authenticated, thread-bound
`x-neo-resume-token` (one nonce per invocation). Only its first distinct
submission on an existing mapped Thread performs takeover: reserve that
Session, reject unresolved prior submissions, inspect the thread, and stop
an old running generation once. Verify the Stop receipt and composer
readiness before sending the new execution's prompt. Rate-limit/unexpected
states are re-observed up to three times; persistent unavailable or maximum
states fail without Send. Existing post-submission recovery/handoff behavior
is unchanged. Ordinary turns, reattachment to an identical user item, and
unmarked clients never auto-stop. The nonce guard is process-local, not
persisted in the Session mapping.

Binding order: a retained `previous_response_id` (with owner ID validation), exact Codex
`thread-id`, then explicit `metadata.session_id` for non-Codex clients.
`metadata.codex_thread_id` is an explicit alternative for callers not using
Codex headers. If none are supplied, **each** POST starts a new conversation.
There is **no message content matching or history-prefix fallback**, even for
identical `hello` messages. A Codex item `id`, when available, identifies the same response while it is retained in memory. A distinct user item starts a new response. If a previous response expired or was lost on restart, an exact existing Thread identity may resolve the verified mapping; without that identity, fail rather than silently create a new conversation.

Only the latest user message is forwarded to ChatGPT. Other incoming roles,
history and tool results are not used for routing or forwarding. No conversation transcript or response status is persisted. For explicit release-test runs only, a bounded user-text prefix and correlation ID are kept in the same memory cache and exposed by authenticated run-scoped read-only evidence.

The Events Bus MCP `publish` tool is shared with Job lifecycle events; no
model-specific MCP response tool is needed. The older `mcp.models chat_report` and `report.mjs` are retired. Event transport is enabled by default; `NEO_MODEL_REPLY_EVENTS=0` is a diagnostic opt-out, not a supported production fallback. A publish receipt alone is never model-completion proof.
Neither the input nor the output is size-routed through Gateway-generated files.

## Response lifecycle and persistence boundary

- Persist **only** the conversation identity mapping for generic model transport: Codex Thread ID, verified ChatGPT Thread ID/URL, optional Project/client identity and mapping metadata.
- Every OpenAI-compatible response, reply fragments, SSE cursor, terminal status and short-lived idempotency entry lives **in memory**. No response JSON files, conversation state machine, or disk replay. Terminal cache entries expire after 15 minutes (or earlier under the bounded cache limit); active turns are retained until they settle.
- A Codex process exiting or restarting does not invalidate the mapping or block a new turn. A Model Service restart starts with an empty response cache; late events for unknown response IDs are ignored. An old response can no longer be fetched; it must never be recreated from disk. WebHelm owns browser submission safety.
- Neo Mobile and Mac Sprite share the local Codex Orchestrator's durable request/outbox contract, separate from generic model responses. Interrupted native Codex turns with no verified completion become uncertain and are never blindly replayed.

## Inline top instructions (no ChatGPT Project required)

Every generic model Turn passes the reporting contract from `TOP_INSTRUCTIONS.md` as an
optional `enforcement_context` field to the WebHelm transport. WebHelm wraps
it in `<top-instructions>` at the beginning of the ChatGPT message. The
contract is the same for the first and all subsequent Turns; recovery reminders
repeat the five-minute reporting rule. A historical private `/v1` single-envelope grant remains a WebHelm-only
compatibility detail, not an Orchestrator transport or progress contract.
The local Codex Orchestrator never uses this grant. A ChatGPT Project is not
required; an existing Project-bound Thread can still be used if configured.

Clients unable to supply the JSON `enforcement_context` field can send the
same turn-scoped text in `x-neo-enforcement-context` as UTF-8 hex (ASCII).
The authenticated endpoint rejects duplicate headers, simultaneous body
and header contexts, malformed text and the same existing 1,500 UTF-16
visible-block limit. The Gateway does not interpret Agent identities.

If the message exceeds WebHelm's 2,000-character direct-send threshold, the
full exact **task** is uploaded as `prompt.md`. The visible composer retains
`<top-instructions>`, the `response_id`, and the instruction to read `prompt.md`
within that size limit, so the model sees the reporting requirements before
opening the attachment. These are WebHelm transport details, not additional
model context or historical messages.

## Deployment and privacy

On Neo Master, the public HTTPS Tunnel still targets `127.0.0.1:8769`.
The existing Auth Bearer token remains in `~/.config/neo/models/token` (0600).
The shared service source is `services/models/src/` (Cargo package `neo-models`). The canonical launchd service runs the native executable with `NEO_MODELS_LIVE=1`. Its private Thread mappings, temporary attachments and separate Orchestrator operational state reside under `~/.local/share/neo/model-gateway`
(0700 directories, 0600 metadata). A local-only experimental deployment may
use an explicit isolated `NEO_MODELS_STATE_DIR` and `NEO_MODEL_GATEWAY_PORT=8786` without live mode.

The retained 3D provider, if configured, is reached through
`NEO_MODELS_LEGACY_ORIGIN=http://127.0.0.1:8770`. No ToyAlive-specific prompt
or data shape is required by the common model API. The old provider is a
migration backend for 3D routes and historical response IDs only.

Run the relevant regression suite with:

```sh
cargo test --locked -p neo-models
cargo build --locked -p neo-models
python3 services/models/tests/gateway_fixture.py target/debug/neo-models
python3 services/models/tests/relay_monitor_fixture.py target/debug/neo-models
```

The local Codex profile remains `~/.codex/neo.config.toml`, with `model=neo`
and `base_url=http://127.0.0.1:8769/v1` on Neo Master.

### URL-prefilled ChatGPT submission

The Neo Models Gateway uses WebHelm's `new-thread` and `new-turn` Actions to
open `https://chatgpt.com/?prompt=...` or `/c/<thread_id>?prompt=...`. The
Actions observe navigation and the Send/Stop controls, click Send **once** when
needed, and require verified delivery. No rich-editor manipulation or injected structured `@Neo` mention is part of the default route. On both new Thread and subsequent Turns, explicitly supplied Responses `reasoning.effort` (or Chat Completions `reasoning_effort`) is mapped to the WebHelm `thinking_level` best-effort option; a missing picker or failed verification is nonfatal. When omitted, WebHelm defaults to high. The Codex catalog also advertises high as the default. Recovery reminders explicitly pass an empty thinking_level to skip picker operations. `NEO_MODEL_APP_MENTION` is an explicit opt-in to
structured App selection; the WebHelm Action handles this separately.

**Release gate:** verify in a real Codex/ChatGPT thread that the connected
Events Bus publish tool remains accessible when no structured App mention is
provided. Do not assume a passing URL navigation test alone proves model
completion; every model turn still requires independent `reply.completed`.
Do not use a dedicated Neo Models browser Tab Group.

**Orchestrator Chat (2026-12-10):** The mobile/Sprite `POST /orchestrator-chat/messages`
path now uses a **resident local Codex app-server** in this same Models launchd
service, with one persistent `localCodexThreadId`. Calls from the Mac Sprite
include `source=sprite`; existing Neo Mobile clients omit it and default to
`neo_mobile`. The queue processes requests in acceptance order with strict
idempotency. `agents/orchestrator.agent.md` is injected as Codex
*developer instructions*; its role is conversational and task delegation,
not task implementation. Codex uses the direct OpenAI provider, resolves its
effective default model at resident startup, and applies that model even on
thread resume. Reasoning effort is `none` (instant/no reasoning); the model
must support it. Generic `/v1` calls still use the existing
WebHelm model transport and retain their independent tests and release gate.
Old Project/Thread mappings and durable request state are not deleted by the
migration. Interrupted local turns become uncertain and are never replayed.
The Orchestrator has **no legacy WebHelm model-client fallback**; only the
resident Codex runner can execute its turns. The agent still returns a
validated JSON envelope, but native `turn/completed` replaces browser
`reply.completed`. Orchestrator SSE and `/pending`/`ack` are transport for
clients, not Events Bus reply events.
Mac Sprite consumes the same SSE feed for nonverbal animations; no additional
MCP, public listener or Node service is required. The **delivery stream is
source-aware**: unfiltered Neo Mobile `pending` excludes Sprite requests, and
unfiltered SSE emits redacted cursor-preserving `queued` placeholders for
Sprite events so deployed iPhones cannot prematurely ACK Mac speech. The Mac
uses `?view=sprite` for status-only monitoring across both devices, and
`?requestId=<its ID>` to read its own response before sending an ACK.

Models owns native Orchestrator helpers in `src/`. Legacy ChatGPT head bootstrap
and WebHelm successor mapping remain only for the pre-migration path. No standalone
Chat Gateway service or MCP is required.

### Direct Sprite/Neo Mobile orchestration

The resident Sol agent directly invokes the existing Neo, Agents Relay and
WebHelm CLIs for authorized missions. There is no dispatcher or route-control
worker. The agent discovers the actual Git root, authors the Objective from
confirmed conversation, applies Specify/Clarify and the existing Relay
independent preflight contract, invokes job create, and reads back job show
before returning a verified decimal-string jobId. It does not implement the Job.
Ordinary questions never authorize a write. Rust observes the successful
same-turn job show output before accepting a non-null jobId.

The resident command sandbox permits writes in its private orchestration
working directory and network access for the existing local services;
no interactive approval prompts. Nested Relay preflight reviewers inherit a separate writable CODEX_HOME inside that directory, referencing the existing configuration and auth files read-only through symlinks; shared Codex databases and project roots remain outside the write sandbox. The agent remains responsible for intent,
authorization and scope. The reply envelope retains control:null for client
compatibility. The service only owns FIFO conversation, native turn completion,
persistence, delivery, and notification. A crashed or uncertain turn is never
replayed; legacy pending dispatcher proposals are retired, never executed.
Generic /v1 retains the separate WebHelm Events Bus contract.
