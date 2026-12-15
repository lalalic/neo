# Neo MCP wrapper

One provider-specific `markcut.mjs` and its Neo.app Federation configuration
wrap the external Markcut MCP provider. The wrapper itself remains independent
of Neo.app Swift code, with a NeoY generic APNs transport, not a Node Core Review service.

Use `markcut.mjs --federation /absolute/path/to/markcut/bin/markcut`
to generate a JSON configuration. Set the existing Federation `markcut`
provider URL to the resulting URL. Standard MCP Tool and Resource calls pass
through unchanged, including MCP Apps UI metadata.

## Agent-facing Preview tools

- `markcut.preview({path, title?, readonly?, review?})` accepts a general optional
  display title (also shown in Neo Mobile Review Inbox).
- `review.preview({path, title?, relay?})` forwards that title unchanged.
  Without `relay` it remains view-only; with a valid Relay execution it uses
  the existing interactive wait/decision path.
- `askquestions({title?, questions, relay?})` is a **top-level** MCP Tool
  (not `markcut.askquestions`), federated from the Markcut wrapper as a lightweight alias:
  `questions` is an array of 1-40 **Markdown** strings. The wrapper generates
  an isolated `.ghost.askquestions.md` with one Markcut Scene per question.
  The player renders Markdown and shows one answer box per Scene with a single
  **Submit** button. Submitted answers are Scene comments (including empty
  answers). On Relay Tasks, Submit uses the existing `approved` transport
  decision to **resume the waiting Task**, not to approve its work product.
  Standalone Submit posts the answer JSON into the caller conversation.
  No separate answer database or Event type is introduced.

Managed previews bind a Relay Invocation via `agents-relay review interactive`
**CLI**, persist requests in the wrapper delivery queue, then wake Neo Mobile
through NeoY's loopback-only generic `POST /mobile/notify`. Markcut remains an
independent compiler and video player.

Do not configure both wrapped and unwrapped instances of the same Markcut Tool.

The wrapper discovers the listener port from Neo.app's deployed
`~/.neo/data/app/deployment.json (or the configured NEO_HOME)`, then submits the review
through the local-only `POST /mobile/notify` REST endpoint. Override via
`NEO_REVIEW_NOTIFY_URL` only for a loopback endpoint. The full request is already
stored in the wrapper before any APNs attempt, and failed APNs delivery does
not lose the request. Neo.app publishes the wrapper's `review.preview` and app-only
`review.preview.acquire` under these exact names (no `markcut.` prefix).
`markcut.preview.media` is an app-only media lookup by compiled content hash;
it is consumed by the phone and does not initiate a review or compile.
`review.preview.acquire` serves pending requests through
the authenticated Neo MCP gateway; the phone ACKs after local persistence.
The Neo wrapper CLI owns terminal review delivery; no separate Review REST endpoint.

### Normalized preview assets

Markcut Vision selects the optional preview source. The publisher freezes only
the selected asset in the existing revision-scoped `/files/markcut/generated/`
mount. The Player chooses it for preview; the original `src` stays intact.
Neither static file handler reads Vision metadata, and hidden caches stay private.

## Independent compiler integration

Neo owns hosted MCP, static publication, URL migration, revision pointers,
and review delivery under `markcut-host/`. It loads the installed Markcut
shared resolve-and-compile pipeline and player, using the ordinary `markcut` mount. The host keeps its per-source revision index in the private app data `markcut-preview/` directory, and compiled transport trees in the existing exports mount. No separate Markcut preview compiler or cache is required. No publisher
variables or publisher configuration are passed to Markcut.
The Federation argument identifies the installed Markcut executable (an older
launch-mcp.sh path is accepted as an installation locator, not executed).

For terminal hosted review, explicitly run:
```sh
node /absolute/path/to/skills/mcp-wrapper/markcut.mjs cli /absolute/path/to/markcut preview video.md --delivery event --event-template event.json
```
Plain Markcut preview stays local. The offline migration
`migrate-markcut-exports.mjs` defaults to dry-run and requires a private backup
directory for `--apply`.

Host integration tests use the installed Markcut test runner:
```sh
NEO_MARKCUT_TEST_ROOT=/absolute/path/to/markcut /absolute/path/to/markcut/node_modules/.bin/vitest run --config skills/mcp-wrapper/markcut-host/test/vitest.config.mjs
node skills/mcp-wrapper/markcut-host/verify-mcp-preview.mjs /absolute/path/to/markcut
```
