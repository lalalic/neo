---
name: mcp-wrapper
description: Integrate independent MCP providers into Neo with a one-file Node.js wrapper plus existing Neo.app Federation configuration.
---

# MCP wrapper

## Goal

Expose any independent MCP provider to Agents through Neo.app's unchanged
Federation boundary. A wrapped tool can perform Neo-owned orchestration while
preserving the original provider's Tool schema, UI metadata and Resources.
Agent Workers invoke **one Relay CLI command**: `agents-relay review interactive --path PATH --id JOB --task-id TASK --execution-id EXEC`. The CLI calls Neo `review.preview`; Agents do not call the lower-level tool directly. With `{path}`,
standalone requests are **view-only** (no controls, notification, Relay state,
or Git action). For a current Relay Task execution, the CLI supplies
`{path,relay:{jobId,taskId,executionId}}` using the authenticated Task execution
identity in Relay's context. The wrapper validates it with the existing
`review.interactive.begin` and waits for an actual decision. The tool call
returns a compile receipt; Relay's Task suspension and eventual resume are
asynchronous. Never infer approval from the receipt. No preview call creates
a Git commit. Markcut remains the media renderer; its original preview is independent of Relay.

For local single-file previews, the Neo Wrapper accepts supported image
(.png, .jpg, .jpeg, .webp, .gif), audio (.mp3, .wav, .m4a,
.aac, .flac, .ogg) and video (.mp4, .mov, .m4v, .webm) paths.
It writes one .ghost.markcut.md next to the media, then calls the
Neo-hosted Markcut Tool. Images display for 5 seconds; audio/video durations and visual aspect ratios
come from ffprobe (visual dimensions capped at 1280px). The same adapter supports managed media review without a Git checkpoint.
New Run Git repositories ignore .ghost.* globally via Neo Run Git
info/exclude; never commit ghost media adapters.

## Markcut example

The single `markcut.mjs` wrapper routes `review.preview` through one `markcut.preview` invocation to the
Neo-owned Markcut host. For managed Relay Tasks it calls
`agents-relay review interactive ...` through **CLI**, not direct HTTP, to bind the running execution, put the Task in `AWAITING_DECISION`,
and recover from a failed render or notification. For standalone preview,
Relay is not called. In Relay-managed mode the authoritative waiting event is
**provider-neutral** (`task.interactive_waiting` with
`source.component: interactive-review`), not `neo-preview` or `markcut`.
The wrapper must reuse the exact execution binding and
Relay's canonical `task.interactive_decision` event template, with no separate invocation ID,
Git commit, revision, or snapshot. Decisions are deduplicated by the existing Task execution. A `review_requested`
receipt is not user approval or Task completion. Markcut owns local compiled media and player; Neo owns publication and hosted MCP;
Neo Wrapper owns only pending delivery requests; Neo Mobile owns Review Inbox
history and user decisions; Relay alone owns durable Task Review state.
**Only Neo Wrapper** validates Relay-specific identities, creates the event
binding, and retains the full request until acquired. Neo transports opaque
review templates; Neo Mobile publishes decisions through Events Bus or ChatGPT.

After a non-readonly preview becomes ready, the wrapper persists the request in
`apns/preview-requests/` and calls NeoY's generic loopback-only
`POST /mobile/notify` for a pointer-only APNs hint. Neo Mobile uses the
Master-authenticated MCP `review.preview.acquire` Tool (`deviceId`, optional
`requestId`, optional `ackIds`) to fetch unsynchronized requests, including on
foreground when APNs was missed. It ACKs only after local persistence, keeps
its history when the Master queue expires, and never treats ACK as approval.
NeoY uses `POST /mobile/device/register` with the existing Master Access Code,
not a Review-specific device API. There is no Review Core REST Inbox, Node
`review.mjs`, or notification-sending MCP Tool.

Generate a machine-specific stdio Federation entry with:

```bash
node skills/mcp-wrapper/markcut.mjs --federation "$HOME/Workspace/markcut/bin/markcut"
```

Install that URL under the existing Federation provider name `markcut`, not
in parallel with the original provider. `stdio-proxy.mjs` is a small reusable
transport helper; each new wrapped provider owns its own `*.mjs` file and
config. Keep MCP Apps UI descriptions, resource URIs and error statuses intact.

Run `node --test skills/mcp-wrapper/test/*.test.mjs` from the `neo` repo.
