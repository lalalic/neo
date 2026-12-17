# Neo Orchestrator Chat — resident Codex shared conversation (2026-12-10)

This document supersedes the old Phase 1 instructions to manually call
`mcp.chat-gateway chat_report`, `chat_bind`, and `chat_send` for every Neo Mobile
turn. **Do not paste those old instructions into the ChatGPT Project.** The
current Models service owns a resident local Codex app-server and uses its
native Turn lifecycle; no WebHelm enforcement context or Events Bus reply
publisher is involved in Orchestrator Chat.
The generic `/v1/responses` model API has a separate [Model Service design](../services/models/README.md) and reporting contract. Its responses are in memory; only the identity mapping persists. The Orchestrator durable outbox remains separate.

## Ownership and route

- **Neo Mobile** owns its visible chat transcript, durable outbox, attachment
  staging, and last processed event cursor. It keeps those through foreground
  changes and app restarts; clearing phone history is a local action.
- **Neo.app/Core** authenticates the phone's existing saved Master bearer and
  proxies the same-origin `/orchestrator-chat/*` routes. Bonjour never supplies
  tokens. The paired `com.neox.app` keeps its Keychain credential across an
  in-place installation of the same bundle identity; a different bundle ID
  cannot assume access to it.
- **Neo Models** (`services/models/src/main.rs`, loopback `127.0.0.1:8769`)
  keeps the **same** authenticated queue, operational state, SSE events and
  delivery ACK contract for both platforms. Requests may set `source=sprite`;
  Neo Mobile's existing requests **without `source`** are treated as
  `neo_mobile`. Requests are serialized in durable accepted FIFO order.
- **Local Codex app-server** is started and retained by the existing Neo Models
  launchd service. Its sole Orchestrator thread ID is persisted separately as
  `localCodexThreadId`, while pre-migration WebHelm mappings are preserved.
  The resident app-server process starts at service boot but does **not**
  persist an empty thread ID: the first accepted real user turn establishes
  the durable Codex Thread. This prevents a phantom thread created by a
  zero-turn warmup from breaking `thread/resume` after restart. An older
  prewarmed ID is cleared only when no new-path user turns were ever
  submitted; existing user conversations and uncertain records are preserved.
  The `agents/orchestrator.agent.md` role is loaded as developer
  instructions on first start and resume. It talks to users and delegates
  authorized work to Neo/Agents Relay, **not** an implementation worker.
  Model provider remains direct OpenAI. The resident app-server resolves the
  effective Codex default model on startup (explicit default profile model,
  otherwise the catalog default) and applies it on start, resume and turns.
  Reasoning effort is `none` (instant/no reasoning); the selected model must
  support it. Generic `/v1` model transport remains unchanged.
- **Mac Sprite** uses the same local Orchestrator HTTP interface and subscribes
  to the authenticated long-lived SSE feed for quick state-based color and
  gesture reactions. It never duplicates the phone's transcript or consumes
  another device's reply ACK. Local OpenRouter Jev may select from a safe
  whitelist of gestures, but it never receives conversation text or secrets.
- **Failure safety**: accepted turns are never auto-replayed after Codex
  transport interruption. An uncertain turn is recorded for reconciliation;
  later queued turns may continue without trying to execute it twice.

Authenticated owner routes (the public HTTPS facade uses the *same* paths):

| Route | Purpose |
| --- | --- |
| `POST /orchestrator-chat/messages` | Same durable 202 acceptance for Mac Sprite (`source=sprite`) and Neo Mobile (source omitted or `neo_mobile`); stable `requestId` and matching `Idempotency-Key` required |
| `POST /orchestrator-chat/attachments` | Stage bounded, idempotent attachment chunks **before** accepting the message |
| `GET /orchestrator-chat/pending` | Recover unacknowledged results and cursor; optional `?requestId=` detects an already accepted retry |
| `GET /orchestrator-chat/events?cursor=N` | Authorized SSE stream with monotonic IDs, replay, 15-second heartbeat, and 409 on expired cursor |
| `POST /orchestrator-chat/ack` | ACK terminal `deliveryId` **after** persisting the reply on the phone; scrub message/attachment data from operational state |
| `GET /orchestrator-chat/health` | Redacted service readiness and queue counters; 503 if existing head mapping is not verified |

## Named interactive video design intent

The Orchestrator Chat alias **design-markcut <target>** (also **#design-markcut**,
"Design Markcut <target>" or "进入 Markcut 设计模式") loads the
discovered Neo Skill named design-markcut. This is an **immediate
WebHelm Session/Markcut Preview** workflow, not an Agents Relay Job or
a new ChatGPT thread. The Skill verifies the source video and working
Neo Node/Profile, obtains the existing shared Markcut Player (the publisher's browserUrl points
  to the original mounted video.md for browser navigation, or the one shared
  /files/markcut/player/browser.html for unmounted sources) without
  changing the mounted video.md path or requiring any /preview-files/ route, then enters Split View only
with the currently focused eligible user Tab. It reuses an existing
verified Session, keeps the Session alive while design continues, and
requires a positive design_mode.status result before claiming success.
"exit design-markcut" exits only the task-owned Session. On older
Chrome that lacks native Split View, report the limitation; the Preview
player's window.markcutPreview bridge still supports playback context
through WebHelm. This alias is injected in the compiled resident Codex
developer role, so deployment of role changes requires rebuilding and
restarting the Models service (preserving the existing thread mapping).

## Native Codex reply and client-delivery contract

The Orchestrator processes **native Codex app-server** notifications:
`item/completed` captures a final agent message; a matching
`turn/completed` verifies the turn finished. The Orchestrator then validates
**one complete `neo.orchestrator.reply.v1` JSON envelope** and stores its
message in the durable `completed` record. It emits authenticated Orchestrator
SSE status and delivers via `/pending` → `/ack`, with independent ownership for
Sprite and Neo Mobile. The complete envelope is validated server-side:

```json
{"schema":"neo.orchestrator.reply.v1","message":{"text":"I assigned your request to Neo.","level":"info","needs":"none","jobId":null},"control":null}
```

`level` is `info` or `attention`; `needs` is `none`, `phone`,
`work_node`, or `retry`; `jobId` is an actual verified job ID or null.
The `control` field is always null; the agent directly executes authorized orchestration. **No Events Bus `reply.text` / `reply.completed`
is sent or awaited by the local Orchestrator.** These event types belong
exclusively to the separate generic `/v1` WebHelm ChatGPT Thread transport,
where they retain their own five-minute reporting cadence and completion
protocol. Native turn completion and client delivery ACK must not be conflated.
All non-null controls are retired and rejected. Local Codex thread continuity uses the persisted UUID and verified
app-server `thread/resume`. No ChatGPT Project/Thread successor logic runs in
this new Orchestrator path; the generic model gateway keeps its own recovery.

## Cross-device reply routing and SSE compatibility

The **conversation thread is shared**, but its **reply delivery receipt is
owned by the originating input**. This prevents Neo Mobile from ACKing the
Sprite's spoken answer before the Mac can play it.

- Mac Sprite sends `source=sprite` and retrieves *its own* final reply using
  `GET /pending?requestId=<sprite-request-id>`. It ACKs after correlated
  voice delivery. The generic `GET /pending` excludes Sprite requests.
- Existing Neo Mobile clients continue to use unchanged `GET /pending` and
  `GET /events?cursor=N`, whose IDs must be strictly sequential. A Sprite
  event is represented to these clients by a cursor-only `queued` no-op
  with **the same event ID** but no reply text or delivery ID. Thus older
  phones advance their cursors without displaying or ACKing Sprite replies.
- `GET /pending?view=sprite` returns all channels' **statuses** without
  conversation text. `GET /events?cursor=N&view=sprite` returns only safe
  status metadata for both inputs. Only this observer feed drives colors,
  movement and gestures; it never ACKs mobile responses.
- After reconnecting or an expired SSE cursor, both platforms reconcile
  pending using their own view and keep the durable original IDs. The model
  remains one resident Codex Thread, not separate per-device conversations.

## Mobile delivery and notifications

A 202 submission receipt is **not** an assistant reply. The phone persists the
owner message first, listens for SSE events, persists each complete reply,
then ACKs its delivery. While Chat is visible it also reconciles `/pending`
periodically, so a completed response remains recoverable if SSE stalls or the
app restarts. No second submission may be fabricated for an uncertain browser
turn. On expiry (SSE 409), reconcile `/pending` before advancing the cursor.

**Ordinary completed chat messages use the in-app history/SSE path, not APNs.**
APNs is reserved for failures, `attention`, and explicit owner `needs`. Apple
acceptance alone never proves that the alert appeared on a physical phone.
Relay Jobs/Review use separately authenticated `/relay/api/mobile/*` REST
routes and their existing owner-safe lifecycle data. Models owns the Relay event/watch behavior; there is no separate Chat Gateway MCP service.

## Verification and deployment

Check Models regression with `cargo test --locked -p neo-models` and the native HTTP/NATS fixtures in `services/models/tests/`, verify the
authenticated health/pending/events endpoints (unauthenticated 401 is
expected), and use **real NeoUse on paired iPhone 17** for message entry,
Send, actual bubble receipt, and app-relaunch history recovery. A UI tap
success is not evidence that text entered the composer: inspect the visible
reply and, when diagnosing, the phone-owned local outbox/history.

The November 21 physical-phone check confirmed a short `qa` request reached
`submitted`, its assistant reply reached `completed`, and both survived app
relaunch. The generic Models Codex CLI release gate is documented separately
in [`services/models/MVP_GATE.md`](../services/models/MVP_GATE.md); a mobile
REST/SSE smoke test does not replace that gate, nor prove a complete real
URL-based conversation handoff or background APNs display.

Real two-turn resident tests must prove that one Sprite message, followed by
one Neo Mobile-compatible message, shares context and the exact same Codex
Thread ID after an app-server restart. Unit tests must prove FIFO ordering and
uncertain turns are not replayed. The generic Model Gateway must still pass its
mandatory Codex MVP1/2/3 release gate in candidate and live modes.

The canonical live Models service is launchd `com.neo.models.gateway`; use
its existing source-backed configuration and restart that **one** service only
when the currently accepted operational state can be preserved. Do not start
an independent public listener, repoint a PM2 service to a disposable
worktree, or enable a duplicate NATS ingress while migrating.

## Agent-owned Job creation

The resident Codex Orchestrator owns the full creation workflow using the
installed Neo and Relay CLIs and their discovered Skills. It resolves the
canonical project, prepares a standalone Objective with confirmed decisions,
applies Specify/Clarify, obtains independent preflight PASS, creates the Job
and verifies its identity using job show before returning jobId. Explicit
create-only requests omit initial planning. For short research/hotfix it
uses the installed WebHelm Action directly. No Rust dispatcher, route enum,
queued external action or second worker exists.

The service observes verified command output for any claimed Job ID, delivers
the native reply, and preserves FIFO and uncertain-turn no-replay semantics.
Legacy ready/attempted proposals are retired on upgrade; submitted historical
receipts remain recoverable. The private agent working directory is writable,
with network access for local services. Nested reviewers use a separate writable Codex runtime with references to existing read-only account configuration, not writes to the shared Codex home. Unrelated actions are not authorized.
See the agents-relay Skill for the authoritative Job lifecycle.
