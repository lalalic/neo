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
| `mini-app.json` | `schema: 1`, `id` (the folder name), `title`, `detail`, `mark` (1–2 characters), `color`, optional `order` (home page place, lowest first), `guest: true`, `server: "server/main.mjs"`, and the permissions below |
| `web/owner/` | The owner's page. Relative URLs only; plain HTML/CSS/ES modules. |
| `web/guest/` | Optional page for one person with a private link. |
| `server/` | Optional Node service holding the product logic. No dependencies to install. |
| `test/`, `README.md`, `docs/` | For developers; never installed. |

`apps/_shared/` holds the code every service uses: import `#service`
(`serve`, `fail`, `FileReply`, `native`, `neoHome`) and `#neos` (image jobs).
`neo app install` puts it in the package. `apps/_shared/test/harness.mjs` runs a
real service against stand-ins; run tests with `node --test apps/*/test/*.test.mjs`.

Optional manifest fields. Everything stays closed until listed:

| Field | Meaning |
| --- | --- |
| `allows` | `camera`, `wasm` (WebAssembly in the page), `files` (the service may serve files outside its data folder, for media the owner keeps elsewhere) |
| `native` | Abilities the service asks of Neo.app with `native(ability, operation, input)`: `recording-plan`, `desktop-sprite`, `paired-node` |
| `vendor` | `[{file, url, sha256}]`: public libraries fetched at install and checked, so large files stay out of the repository |
| `was` | The app's former address; Neo.app redirects it |
| `files` | `[{ext, type, label}]`: the kinds of file the app owns, each by a compound extension (`.rp.json`, `.mc.md`). Needs a `server`. |

| Owner | Responsibility |
| --- | --- |
| Harness, `neo app` | Install, update, roll back, start and stop. A version that does not start gives way to the former one. |
| Neo.app host, `https://my.neo.qili2.com/apps/<id>/` | Sign-in, guest links, request checks, headers, pages, forwarding. Reads what the Harness installed on each request, so no app needs a Neo.app restart. |
| The app | Its pages, rules and data, and WebMCP tools `<app>_<verb>` for every action the owner can take. |

Neo.app holds no app code. Add to it only a small ability in
`NeoMiniAppNative.swift` for screen, camera, microphone, desktop or node access
that a page and a Node service cannot have.

## Files an app owns

An app that works on files claims their compound extension in `files`, for
example the recording plan `.rp.json` and Markcut `.mc.md`. Its service
collects them from the Neo Projects folder (NEO_ROOT) only, never from Finder
or the rest of the disk, so no list of files is kept anywhere else.

- **One owner per extension.** `neo app install` refuses an extension another
  app already claims, installed or in the Harness. `neo app files` lists every
  claim and any clash; `neo app files /abs/file.rp.json` names the app that
  opens a file and its page address, `/apps/<id>/#file=<path in NEO_ROOT>` (pages take no query string).
- **A type inside each file** is a light check against a rename: `"type":
  "record-plan"` in JSON, `type: markcut` in Markdown front matter. A file
  without it is still listed, marked `no_type`; one with another type is marked
  `wrong_type`.
- **Shared code.** `import { fileRoutes, collect, readFile, neoRoot } from
  '#files'`. Spread `fileRoutes({ summarize })` into `serve()` for
  `GET api/files` (the list, newest first) and `POST api/file` (`{path}`, one
  file with its text and parsed data). `readFile` only opens the app's own kind
  of file, inside NEO_ROOT, without following links. Scans skip `.git`,
  `node_modules`, build output and `.evals`.
- **Parity.** The page lists the files and opens `#file=`; WebMCP has
  `<app>_list_files`, `<app>_read_file` and `<app>_show_file`.

The home page (`/apps/`) collects its cards from these manifests. A folder with
only `mini-app.json` and `opens: "/its-path/"` is a card for a page that another
service serves: Neos (`services/neos-store`) and the Agents Relay dashboard.

## Service contract

- `NEO_APP_RUN` names a JSON file with `port` and `token`; `NEO_APP_DATA` is the
  app's private folder. Listen on `127.0.0.1` only and refuse any request without
  `authorization: Bearer <token>`. `GET /health` answers `{"id": "<id>"}`.
- The host sends `/owner/...` or `/guest/...` for `api/` and `media/` after
  checking who asks. The app decides what each may see and do. Cookies are never
  forwarded; only `content-type` and `x-app-*` headers are.
- Answers are JSON. To serve a file, return `new FileReply(path)` (a path
  under NEO_APP_DATA, or absolute with `allows: ["files"]`); the host streams it
  with Range support.
- Page requests send `x-neo-app: 1`. Request bodies are at most 4 MB; send larger
  files in pieces.
- Guest links: the owner page calls `_host/guest` (`{"action":"new"|"revoke"}`),
  the guest page posts the key from `#key=` to `_host/enter`. The key opens only
  that app's guest side. Apps never store it.
- `neo app` ends the service and its child processes on every update. Start long
  or paid work outside the process tree and follow it by a receipt file, as
  `apps/digital-human/server/runs.mjs` does.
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
- **Locked down by default.** Strict CSP (`default-src 'none'`, self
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
