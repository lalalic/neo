# Orchestrator Chat → Dot: source-grounded adapter design

Status: **design only** (2026-12-18). No provider switch, live send, credential copy, deploy, or release.
Checked upstream OpenAI Codex source commit: `96316fb2aea915494a90e93b61f01c33be177b54`.
Prior Neo prototype: `hotfix/dot-thread-runner` (`d70d776`), **not production-ready**.

## Decision

Retain Neo Models' authenticated `/orchestrator-chat/*` API, durable accepted FIFO, independent Sprite/Mobile SSE and delivery ACK, Relay delegation ownership, and native Codex fallback. Move the Dot-specific work behind a new provider adapter. **Do not** send `/dot` through `turn/start`, screen-scrape the TUI, use a terminal PTY as a production protocol, or interpret a private Codex turn as a Dot room reply.

The production-quality transport target is a small **headless Codex Dot bridge** that reuses upstream Codex Dot authentication and messaging implementation. Prefer official/upstream App Server methods if introduced. Until then, maintain a pinned, isolated bridge extracted from Codex's source (not a copied, ad hoc HTTP client). It must expose its own versioned, local-only structured API to Neo, and fail closed when upstream backend behavior changes.

This is a minimal **Neo public-interface** migration, but **not** a one-line Codex runner change.

## Source findings and implications

| Codex source at checked commit | Observed behavior | Required Neo response |
| --- | --- | --- |
| `codex-rs/tui/src/dot/transport.rs` | Room messages use `request_id` and `idempotency_token`; `send` verifies the returned message's request ID and reconciles with history. | Persist a unique send UUID *before* the first POST, and use the same ID for any explicitly safe retry. |
| `codex-rs/tui/src/dot/transport.rs`, `snapshot` | Resolves account, viewer, Dot membership and room identity; guards against another viewer/account. | Verify and persist account+viewer+Dot+room binding; reject account or room changes. |
| `codex-rs/tui/src/dot/live.rs` | WS subscription has offsets, catch-ups, gap detection, and HTTP history fallback; room activity uses a separate live-presence lease. | Use WS for fast notification, history for authoritative convergence, including reconnect/restart. |
| `codex-rs/tui/src/app/dots/sending.rs` | Per-room send order, retry identity, and pending local messages are explicitly handled. | Maintain one shared Dot room queue; never invent a second message after an ambiguous send. |
| `codex-rs/tui/src/dot/transport.rs`, `Message` | Participant messages have `role: user` and must be identified by `account_user_id`; there are parent/root IDs and deletions. | Do **not** match based on role, text or arrival order alone; require sender+request/parent identity. |
| Codex `app-server-protocol` / `app-server` | No Dot send/read/watch RPC at this checked revision. | A separate headless bridge or upstream protocol extension is required. |

Source links (pinned to revision):
- https://github.com/openai/codex/blob/96316fb2aea915494a90e93b61f01c33be177b54/codex-rs/tui/src/dot/transport.rs
- https://github.com/openai/codex/blob/96316fb2aea915494a90e93b61f01c33be177b54/codex-rs/tui/src/dot/live.rs
- https://github.com/openai/codex/blob/96316fb2aea915494a90e93b61f01c33be177b54/codex-rs/tui/src/app/dots/sending.rs
- https://github.com/openai/codex/blob/96316fb2aea915494a90e93b61f01c33be177b54/codex-rs/tui/src/app/dots/history.rs

## Ownership and interfaces

```text
Mac Sprite / Neo Mobile
       |  (unchanged HTTP, SSE, ACK, attachments)
Neo Models Orchestrator [durable queue + per-request journal]
       |
       +-- CodexThreadRunner  --> resident Codex app-server [current live fallback]
       |
       +-- DotThreadRunner    --> local structured Dot bridge [opt-in canary]
                                         |
                               Codex login + Dot room verification
                                         |
                       HTTP send/history + WS events/presence
                                         |
                                personal Dot room
```

Use the existing canonical `~/.neo/config.toml` `[orchestrator] provider` key.
- During canary and until the release gate passes, **default remains `codex`**.
- Explicit `provider = "dot"` is opt-in; invalid values fail startup. Only after full validation may absence mean Dot by default.
- A provider change does not erase the other provider's thread/room binding.
- No silent Codex fallback **after a possibly accepted Dot send**, since this can duplicate orchestration.
- Generic `/neo-model/v1`, WebHelm, Events Bus and phone routes remain untouched.

## Persisted state (before making side effects)

For each accepted Neo request, persist a Dot journal subrecord in the existing Orchestrator state (or a transactionally coupled SQLite table):

```json
{
  "provider": "dot",
  "binding": {
    "accountFingerprint": "<non-secret>",
    "viewerId": "<verified>",
    "dotId": "<verified>",
    "roomId": "<verified>",
    "dotMemberId": "<verified>"
  },
  "sendRequestId": "<uuid-v4>",
  "sendState": "prepared | sending | confirmed | uncertain",
  "sentMessageId": "<server message ID or null>",
  "roomCursor": "<last reconciled offset or null>",
  "replyMessageId": "<verified message ID or null>"
}
```

`sendRequestId` must be generated and fsync-durable **before** the HTTP POST. Avoid choosing it inside a synchronous `run()` with no callback to persist it. The existing runner trait currently accepts a prompt and a thread-binding callback, but not a stable provider send context. Extend it with an explicit `requestId` and a transactional journal update callback, or move Dot send/reconcile state transitions into the Orchestrator. Never substitute `localCodexThreadId` for Dot room identity.

State machine:

```text
accepted -> prepared -> send-intent (durable) -> send-confirmed -> awaiting-reply
                        |                    |
                        +--> uncertain ------+----> reconcile history (NO new request ID)
                                                  |
                             verified final Dot room message -> completed -> owner ACK
                             timeout/offline -> awaiting-reply or uncertain (nonterminal)
```

On restart, reconcile prepared/sent/uncertain requests from room history with stored identity and request ID; do not automatically resubmit an unknown POST, and do not mark it failed merely because the local worker timed out. A verified late reply can still settle the request once. Keep subsequent FIFO entries from deadlocking indefinitely, while retaining correlation watches for late messages.

## Response acceptance (strict)

1. Verify current ChatGPT account, room, viewer and Dot member still match the stored binding; use Codex auth refresh and membership checks without copying raw login credentials into files or logs.
2. Confirm the outbound message's server ID matches the persisted `sendRequestId` in the **same** room.
3. Accept an inbound message only from the verified Dot member, not deleted, with canonical server ID; require an exact correlation to the request (validated `requestId` in structured output, plus `reply_to`/root when available). An unrelated Dot message is not a reply.
4. Parse one final complete `neo.orchestrator.reply.v1` envelope; ignore progress, typing, task-associated events, and malformed/unmatched messages as terminal outcomes. Reject fake `jobId` success.
5. Write the final envelope, Dot reply ID, and Neo completed event **atomically** before publishing SSE. Clients still follow their existing `/pending` → `/ack` flow. Recovered duplicate inbound events must not create duplicate terminal delivery.
6. If the Dot only emits a private model/turn output without a corresponding verified messaging-room message, treat the request as still unconfirmed.

Do not depend on prompt-only developer-role emulation for production permissions. Ensure the Dot is configured with the Neo Orchestrator role and demonstrably has the required authorized Neo/Relay tools; if unavailable, report the missing capability rather than claiming a Relay job was created.

## Errors found in the prior prototype

- Its `DotThreadRunner::run()` creates a fresh nonce locally and only persists the room ID via `started()`; an interrupted send has no durable request nonce or server message ID for deterministic recovery.
- It performs 3-second HTTP polling with a 180-second terminal timeout; it omits the upstream WebSocket offset/catchup and presence-based activity protocol.
- It requires a JSON echo of the nonce but has no resumable inbox worker and no independent verification of delivery after a long-running Dot turn.
- It retrieves authenticated bearer material via a newly spawned app-server and has its own private protocol/client rather than reusing upstream Codex login/transport semantics.
- Its branch fork predates changes now present on `main` and pins an obsolete model/effort; merging directly would regress the current default-model/instant setting.
- The prototype's opt-out config default selects Dot; do not release that switch before real E2E proof.

## Implementation order / release gates

1. **Headless bridge contract**: `resolve()`, `send(requestUuid, content, files)`, `history(after/before/root)`, `subscribe(offset)`, `checkLogin()`. Version the transport; use a pinned Codex source revision; no terminal UI, no copied secrets.
2. **Durable protocol**: extend the runner context with Neo request ID and journal callback; implement the state machine and crash-safe replay protection. Use structured matching with server message ID, parent, sender, account, and nonce. Restore after restart.
3. **Deterministic tests**: send ACK lost, POST timeout-but-accepted, unread catch-up, WS reconnect/gap, message deletion/edit, duplicate/out-of-order events, account switch, Dot restart, two clients interleaved, unknown room, late reply, malformed/forged `jobId`, bad attachment, unsupported MIME. Prove exactly one `completed` and one owner delivery for each request.
4. **Real, opt-in, single inert request**: intended account/room verified; outbound `request_id` and server ID matched; actual Dot-authored messaging-room final reply matched, valid envelope. The old test that saw only a private turn output **does not pass**.
5. **Capability/continuity tests**: the same Dot context across Sprite and Neo Mobile, app/service restart, real Neo tool permission and a read-only request, then authorized Relay dispatch with verified job receipt; phone/Sprite SSE and ACK recovery.
6. **Promotion**: only after all gates, enable Dot as implicit default, keep explicit `provider="codex"` rollback, monitor reply latency/uncertain rate/account mismatches, and preserve the existing native Models regression/E2E gate.

**Current disposition:** no code/host production migration; existing Codex backend stays live. Source examination alone cannot establish that personal Dots offer a supported headless API, preserve developer-role instructions, or can invoke Neo MCP tools; these are explicit release blockers.
