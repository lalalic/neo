# Neo 小程序 (Neo mini app)

The recommended app mode whenever a Neo capability needs an interface for the
owner. **Neo.app provides native support; the page provides the workshop.**
Every page app also provides WebMCP, so the same page is used by the owner and
by AI. Open it in WebHelm Design Mode: the app beside the owner's agent tab.

Use it instead of adding a native popup or window. A native surface is kept
only for what a page cannot do or must not show, for example the floating
prompt panel that has to stay out of a screen recording.

## Shape

| Part | Owner | Contents |
| --- | --- | --- |
| Native support | Neo.app (`neox/mac/NeoY`) | Screen, camera, microphone, speech, files on this Mac, OS permissions, long work; one store that both the page API and the Neo.app MCP tool use. |
| Workshop page | Site app on the owner's Neo site, `https://my.neo.qili2.com/<app>/`, next to Sprite Studio | The working surface: lists, media, results, evaluation, editing, discussion. Plain HTML/CSS/ES modules bundled in Neo.app resources. |
| Agent surface | The same page | WebMCP tools (`document.modelContext.registerTool`), named `<app>_<verb>`, for every action the owner can take, plus read tools for context (selection, playhead, state). The same calls on `window.<appName>` for browsers without native WebMCP (WebHelm `js(...)`). |
| Agent tool | Neo.app MCP facade (optional) | Start/open the app and read status without a browser; returns `page_url`. |

## Rules

- **One site, one sign-in.** Serve from Neo.app's gateway on the personal host
  with the existing personal-site cookie and login return path. No new port,
  server or credential.
- **Locked down like Sprite Studio.** Strict CSP (`default-src 'none'`, self
  scripts/styles/media/connect), `frame-ancestors 'none'`, no service worker,
  navigation checks for the document, `sec-fetch-site: same-origin` plus an app
  intent header on the JSON API, `Origin` check on writes, size limits.
- **Media only by reference.** A media route serves only files the app's data
  references (no path parameters), with Range support; serve H.264 MOV as
  `video/mp4` so Chrome plays it.
- **Parity.** Each user action in the page is a WebMCP tool with the same
  effect, and each tool is visible in the page. Mark reads `readOnlyHint` and
  actions that start capture, spend or publish `consequentialHint`. Tools do not
  grant new authority: approvals, publication and payment keep their gates.
- **Design Mode first.** The Neo.app entry (menu item, MCP `start`) starts or
  reuses a WebHelm Session on the page and enters Design Mode beside the
  owner's focused tab; it falls back to opening the page in the default
  browser.
- **Live state by polling** a status endpoint (fast while native work runs,
  slow when hidden); do not hold long connections.
- **Data stays where the work lives.** Keep files with their product (for
  example a product's `.market/` library); Neo data only remembers where.

## Reference implementation

The recording plan (录制计划) in neox: `RecordingPlanSite.swift` (routes,
checks, status, commands, media, Design Mode entry), `Resources/RecordingPlan*`
(page with `recording_plan_*` WebMCP tools and `window.neoRecordingPlan`),
`CaptureTour.swift` (shared store and `tour` MCP facade) and
`docs/recording-plan.md`. Sprite Studio and Studio Live are the earlier site
apps on the same host.

## Checklist before calling a Neo 小程序 done

1. Page loads on the personal host after sign-in; unauthenticated document,
   API and media requests get 303/401/403.
2. Every page action has a WebMCP tool; `webmcp.tools()` in a WebHelm Session
   lists them and a read tool returns the real current state.
3. Media plays in Chrome (including MOV) with seeking.
4. Design Mode entry pairs the page with the focused tab; the fallback opens it.
5. Native work started from the page or a tool shows up in the page state.
