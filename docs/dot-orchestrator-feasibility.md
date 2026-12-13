# Minimal Dot Orchestrator migration — feasibility spike

Status: connectivity verified on Neo Master, 2026-12-13; production migration NOT approved by acceptance tests. No runtime change.

## Observed evidence

- Installed production Codex CLI 0.165.0 has no `tui_dots` feature. Isolated official npm release 0.177.4 exposes the flag, but opening the personal Dot in standalone mode returned `The room belongs to another viewer`.
- Isolated official npm prerelease 0.178.0-alpha.5, using the existing authorized ChatGPT login and a private temporary Codex home, opened the actual personal Dot. No production daemon/config was restarted or modified by the test.
- A single synthetic nonce request (`NEO_DOT_MVP_7D3483B60D5F`) was sent through the official `/dot` UI. The terminal decoder failed while waiting, so the request was not repeated. Reopening the same Dot recovered both the user message and the exact Dot reply: `DOT_ROUND_TRIP_PASS`.
- Generated App Server JSON schemas (stable and alpha, including experimental methods with `tui_dots` enabled) expose no Dot messaging RPC. An isolated App Server with the feature enabled accepted a remote TUI connection, but `/dot` reported `Dot conversations require a local Codex session`. The feature cannot simply be sent as a Codex `turn/start` prompt.
- Public upstream changes: [Dot TUI #66228](https://github.com/openai/codex/pull/66228), [room account verification #67298](https://github.com/openai/codex/pull/67298). Upstream TUI Dot transport/session/live modules are separate from normal Codex threads. No third-party Dot client was installed or trusted.

## Minimal implementation boundary

Reuse the existing `ThreadRunner` trait in `services/models/src/local_codex.rs`. `services/models/src/main.rs` selects the runner; `orchestrator.rs` owns accepted FIFO requests, response validation, native delegation and SSE/delivery ACKs. Keep Sprite, Mobile, Relay, WebHelm, Events Bus and generic `/v1` unchanged.

A Dot runner needs a headless structured send/read transport (prefer upstream supported API or an upstream transport-based shim), verified room identity, distinct persistent provider mapping (do not overwrite `localCodexThreadId`), and stable request/reply correlation. Persist accepted send identity before acknowledging it; reconcile ambiguous sends without replay. Preserve the existing `neo.orchestrator.reply.v1` envelope and delegation controls. A personal Dot does not automatically inherit Codex developer instructions; test role and response contract, as well as attachments and actual Neo tool access. Do not treat arbitrary unsolicited Dot messages as replies to the current request. Terminal output matching was used ONLY for connectivity evidence, not production routing.

Do not enable a Dot backend until structured send/reply, two-turn continuity, restart/reconciliation, role/tool access, per-channel delivery and existing candidate/live Models release gates pass. Leave Local Codex as the active default until then. Do not silently fall back after an uncertain send. MCP Events is out of scope for this migration.
