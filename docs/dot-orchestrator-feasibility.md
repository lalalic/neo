# Minimal Dot Orchestrator migration — feasibility spike

The source-grounded implementation decision and release gates are in [dot-orchestrator-solution.md](dot-orchestrator-solution.md) (2026-12-18).

Status (2026-12-16): the owner verified the official terminal entry point on Neo Master. Neo’s headless adapter has not passed its release gate. No runtime change.

## Observed evidence

- At the initial Dec 13 check, installed Codex CLI 0.165.0 had no `tui_dots` feature. Isolated official npm release 0.177.4 exposes the flag, but opening the personal Dot in standalone mode returned `The room belongs to another viewer`.
- Isolated official npm prerelease 0.178.0-alpha.5, using the existing authorized ChatGPT login and a private temporary Codex home, opened the actual personal Dot. No production daemon/config was restarted or modified by the test.
- A single synthetic nonce request (`NEO_DOT_MVP_7D3483B60D5F`) was sent through the official `/dot` UI. The terminal decoder failed while waiting, so the request was not repeated. Reopening the same Dot recovered both the user message and the exact Dot reply: `DOT_ROUND_TRIP_PASS`.
- Generated App Server JSON schemas (stable and alpha, including experimental methods with `tui_dots` enabled) expose no Dot messaging RPC. An isolated App Server with the feature enabled accepted a remote TUI connection, but `/dot` reported `Dot conversations require a local Codex session`. The feature cannot simply be sent as a Codex `turn/start` prompt.
- Public upstream changes: [Dot TUI #66228](https://github.com/openai/codex/pull/66228), [room account verification #67298](https://github.com/openai/codex/pull/67298). Upstream TUI Dot transport/session/live modules are separate from normal Codex threads. No third-party Dot client was installed or trusted.

## Dec 16: shipped terminal entry point vs. headless transport

- Neo Master now runs Codex CLI **0.178.0**. It recognizes the experimental
  `tui_dots` flag. The owner confirmed `/dot` opens and works on Neo Master
  after enabling the flag. This supersedes the older build's account-opening
  failure for this machine; it does not verify Neo's adapter.
- Upstream [the Dot TUI change](https://github.com/openai/codex/commit/2233acc)
  opens a distinct personal Dot room, preserving the Codex coding thread.
  At [the checked upstream main revision](https://github.com/openai/codex/tree/93fa3c4db59f6e85703253ce68cd54c8fac4f958/codex-rs/tui/src/app/dots),
  Dot account, sending, and reply handling are still private TUI modules.
  The installed 0.178.0 App Server's generated experimental TypeScript
  contains no Dot/room/messaging request or notification. `/dot` is not a
  `turn/start` input and does not convert an existing Codex thread.
- The shared Codex daemon is not Neo Models' resident `app-server --stdio`
  child. Changing the terminal daemon's flag does not switch the backend for
  Sprite or Neo Mobile.
- The separate `hotfix/dot-thread-runner` prototype at `d70d776` bypasses
  the UI using structured messaging derived from the TUI implementation.
  Registration of a message in the room was verified, but earlier tests
  did not observe correlated room replies before timeout. Two probes did
  reach the Dot and produce exact JSON as turn output; that output is not
  a room-message receipt. This is evidence of a delivery-boundary mismatch
  for those probes, not proof that all misses have the same cause.
  The transport is not documented as a stable public headless interface.

## Minimal implementation boundary

Reuse the existing `ThreadRunner` trait in `services/models/src/local_codex.rs`. `services/models/src/main.rs` selects the runner; `orchestrator.rs` owns accepted FIFO requests, response validation, native delegation and SSE/delivery ACKs. Keep Sprite, Mobile, Relay, WebHelm, Events Bus and generic `/v1` unchanged.

A Dot runner needs a headless structured send/read transport (prefer upstream supported API or an upstream transport-based shim), verified room identity, distinct persistent provider mapping (do not overwrite `localCodexThreadId`), and stable request/reply correlation. Persist accepted send identity before acknowledging it; reconcile ambiguous sends without replay. Preserve the existing `neo.orchestrator.reply.v1` envelope and delegation controls. A personal Dot does not automatically inherit Codex developer instructions; test role and response contract, as well as attachments and actual Neo tool access. Do not treat arbitrary unsolicited Dot messages as replies to the current request. Terminal output matching was used ONLY for connectivity evidence, not production routing.

MCP Events remains out of scope for this migration.

## Next acceptance gate

Keep the existing Codex backend active. Do not merge or enable the
prototype's implicit default-to-Dot selection. If a supported structured
transport becomes available, use the canonical Neo configuration (not a new
environment flag) for an explicit test selection and preserve both provider
identities. Do not scrape a terminal or copy login credentials.

First validate one inert, explicitly authorized request against the intended
account and room. Require a confirmed user-message ID, a **delivered** Dot
room message attributable to that request and the expected sender, and the
valid response envelope. A private turn result, unrelated incoming message,
or terminal redraw is not completion. Persist correlation before sending
and reconcile on restart without resending; never silently fall back to Codex
after an uncertain send.

Only then test continuity across Sprite and Mobile, restart recovery and
delivery ACK for both, followed by attachment and read-only Neo tool
acceptance. The existing native Models release checks still apply. A
successful TUI conversation alone does not satisfy these gates.
