# Neo 小程序 (Neo mini app)

The recommended app mode whenever a Neo capability needs an interface for the
owner. **Neo.app provides native support; the page provides the workshop.**
Every page app also provides WebMCP, so the same page is used by the owner and
by AI. Open it in WebHelm Design Mode: the app beside the owner's agent tab.

Use it instead of adding a native popup or window. A native surface is kept
only for what a page cannot do or must not show, for example the floating
prompt panel that has to stay out of a screen recording.

## Shape

Each new app is one folder in the Harness: `apps/<id>/`.

| Path | Contents |
| --- | --- |
| `mini-app.json` | `schema: 1`, `id` (the folder name), `title`, `detail`, `mark` (1–2 characters), `color`, optional `order` (home page place, lowest first), `guest: true`, `server: "server/main.mjs"` |
| `web/owner/` | The owner's page. Relative URLs only; plain HTML/CSS/ES modules. |
| `web/guest/` | Optional page for one person with a private link. |
| `server/` | Optional Node service holding the product logic. No dependencies to install. |
| `test/`, `README.md` | For developers; never installed. |

| Owner | Responsibility |
| --- | --- |
| Harness, `neo app` | Install, update, roll back, start and stop. A version that does not start gives way to the former one. |
| Neo.app host, `https://my.neo.qili2.com/apps/<id>/` | Sign-in, guest links, request checks, headers, pages, forwarding. Reads what the Harness installed on each request, so no app needs a Neo.app restart. |
| The app | Its pages, rules and data, and WebMCP tools `<app>_<verb>` for every action the owner can take. |

Add code to Neo.app only for screen, camera, microphone or other native access.
The recording plan, Digital Human and the studios predate this shape. Until each
is moved, its folder holds only `mini-app.json` with `opens: "/its-path/"`.

The home page (`/apps/`) collects its cards from these manifests: installed apps,
and folders with `opens` in the active Harness. It keeps no list of its own.

## Service contract

- `NEO_APP_RUN` names a JSON file with `port` and `token`; `NEO_APP_DATA` is the
  app's private folder. Listen on `127.0.0.1` only and refuse any request without
  `authorization: Bearer <token>`. `GET /health` answers `{"id": "<id>"}`.
- The host sends `/owner/...` or `/guest/...` for `api/` and `media/` after
  checking who asks. The app decides what each may see and do. Cookies are never
  forwarded; only `content-type` and `x-app-*` headers are.
- Answers are JSON. To serve a file, answer 200 with `x-neo-file: <path under
  NEO_APP_DATA>`; the host streams it with Range support.
- Page requests send `x-neo-app: 1`. Request bodies are at most 4 MB; send larger
  files in pieces.
- Guest links: the owner page calls `_host/guest` (`{"action":"new"|"revoke"}`),
  the guest page posts the key from `#key=` to `_host/enter`. The key opens only
  that app's guest side. Apps never store it.
- The service can stop at any time. Recover unknown work as unknown; never repeat
  a publication or payment by itself.

```bash
neo app list
neo app install <id> --apply        # from the Harness; also updates
neo app rollback <id> --apply
neo app start|stop|restart|remove <id> --apply   # remove keeps the data
```

## Rules

- **One site, one sign-in.** Serve from Neo.app's gateway on the personal host
  with the existing personal-site cookie and login return path. No new public
  port, sign-in or credential; an app's service is loopback only.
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

`apps/doodle-order/`: owner and guest pages, a small service split by
responsibility, and browser jobs through WebHelm Actions.

## Checklist before calling a Neo 小程序 done

1. Page loads on the personal host after sign-in; unauthenticated document,
   API and media requests get 303/401/403.
2. Every page action has a WebMCP tool; `webmcp.tools()` in a WebHelm Session
   lists them and a read tool returns the real current state.
3. Media plays in Chrome (including MOV) with seeking.
4. Design Mode entry pairs the page with the focused tab; the fallback opens it.
5. Native work started from the page or a tool shows up in the page state.
