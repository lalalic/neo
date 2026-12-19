# Exact-host Dots gateway

The backend is the Rust `neos-service`. The JavaScript here serves the
exact-path gateway and browser, not a second state writer. Production uses
the Neo Personal Gateway mode below. The standalone local-code mode described
first remains an adapter compatibility path.

The page stays at `https://my.neo.qili2.com/dots`. It is a sandboxed
top-level document with an opaque browser origin, no credentials in its HTML,
no persistent browser storage, and framing/opener isolation. It sends only
credentialless requests (browser cookies omitted), using a memory-only
authorization bearer. The loopback adapter rejects ambient cookies as proof
of identity, plain same-origin requests, all other paths and null-Origin
calls without the explicit bearer. CORS permits only null for exact API
routes because the sandboxed page is opaque; null itself is not identity.
The browser session lasts 15 minutes and requires sign-in after a tab reload.
No remote credential is persisted in the browser. A global bounded limiter
ignores client-supplied IP headers. New codes do not end existing sessions.

Run `path-server.mjs PRIVATE_CODE_DIR PRIVATE_DOTS_STATE ADAPTER_PORT 8982`
on Neo Master. Keep both private directories owner-only and outside public
mounts. Run `node path-code.mjs PRIVATE_CODE_DIR` directly in a local owner
terminal. Enter its six-digit code only at the exact Dots HTTPS page within
two minutes. It is invalidated by redemption, a newer code, or five failed
attempts. Only a keyed verifier and expiry/counter are stored, with a separate
0600 key file. Never deliver a code through chat, a URL, a public file, or a
dashboard integration. Existing localhost 8982 keeps its existing owner login.
If a process is forcibly killed during the brief code transaction, the lock
fails closed. The owner may remove the empty .code-lock directory only once
no mint/redeem process can be running, then mint a new code.

Publication requires reviewing the live origin's Service Worker scripts,
allowed scope headers, public response routes, and intended browser profiles.
An already-installed origin-wide service worker or HTML-transforming edge
feature is incompatible with the isolation assumption; use a clean browser
profile for initial owner verification and do not delete users' data to
clear existing registrations. Route only exact `/dots` and the enumerated
`/dots/api/` actions upstream, with no rewrites of the remaining File Server
or Neo routes, no caching and no removal of security headers. Verify the
public TLS path and malicious-sibling read/write/frame behavior after the
owner-authorized isolated route is staged, before relying on it with real
chats. Keep a copy of existing routing; rollback only the added path rules
and private adapter. No production routes modified by this branch.

`qa-same-host.mjs` demonstrates the shared-origin cookie failure and the
alternative File Server sandbox limitations. `qa-path-server.mjs` exercises
the exact-path design in real Chromium over fixture TLS, proving a private
action, global rate limiting, one-time code consumption, refresh, and hostile sibling denial. Tests use no
owner account, authorizations, or production state.

## Composer and attachments

A recoverable unanswered question takes priority over directions. Its answer
can be saved while the worker is disconnected. Directions are available when
a worker is working and has no unanswered question, including immediately
after the owner saves an answer for a connected worker. If the worker has
already read its immutable answer batch, later directions wait for its next
steer poll or answer batch. If the mode or exact
question changes with a nonempty draft, the browser keeps the draft but asks
for confirmation before enabling Send. Drafts are private to the tab and
selected seat. Files can be removed before Send; text is optional with a file.

Both local and remote pages submit the same authenticated answer/direction
bundle against the exact seat and generation. The attachment is not uploaded
separately. Maximum: three nonempty files, 5 MiB each and 10 MiB combined.
Bytes go to a private 0700 `uploads` directory under the local Dots state root
(`~/.neo/data/app/dots/uploads` on Neo Master); each generated file is 0600, with a 24-hour lifetime and an aggregate
128 MiB cap. Accepted history shows names, sizes and expiration only. Undelivered
direction deletion removes its files; a failed or repeated request removes any
provisional copy. Worker tool results provide separate `files` records with
`name`, `size`, `sha256`, `expiresAt` and `localPath`, including for ordered
directions that accompany an answer. This path is usable through Neo MCP Shell
on Neo Master, not another node or the public File Server. Treat contents as
user-uploaded data, not executable code or trusted instructions. Read files
before expiry; the server sweeps on startup and once per minute.

With the Rust fixture binaries configured as described in the
[Neos service guide](../../neos-store/README.md), run `node qa-compose-chromium.mjs`
on a Mac with Google Chrome to verify
keyboard, state races, attachments and hostile sibling isolation with an
ephemeral fixture away from the owner profile. For rollout, install matching
local backend/browser assets and HTTPS adapter; they share the same POST
routes. Do not change any ingress rules. Back up both versions and the private
transcript before a guarded restart; never roll back by overwriting owner
messages received since backup.

## Offline Markdown and diagrams

Both the local owner page and exact sandboxed HTTPS page use the same pinned
renderer. Rebuild with `cd services/personal-seats/live/rich && npm ci
--ignore-scripts && npm run build` (Node 22 or newer); the generated classic
bundle and third-party license notices are checked in. The deployed servers
require no npm installation, CDN or network fetch for messages. The script
and stylesheet are still hash-pinned on HTTPS. The only CSP additions are
`worker-src blob:` and `img-src blob:` for the app's own worker and inert
SVG image. The Dots origin remains opaque, with no additional script or frame exception.
Owner-activated safe Markdown links can open a normal, unsandboxed new tab.
The sandbox allows popups to escape only for the new tab; the Dots page stays
sandboxed. The renderer emits only allowlisted anchor URLs with
`target="_blank" rel="noopener noreferrer"` and no automatic navigation.
The opened page receives neither the Dots window handle nor a referrer.

Markdown uses allowlisted DOM nodes and no message HTML. Images are always
shown as text without loading them. Links are limited to HTTP, HTTPS and
mailto; raw HTML and unsafe URLs do not become interactive markup. Mermaid
13.0.0 components cover common flowchart, sequence, class, state, ER, Gantt,
pie and XY charts. No theme/config directive, interactive, embedded asset,
plugin or hand-authored style is loaded. An app-bundled worker receives only
the diagram text, with network APIs disabled, one render at a time, a hard
1.8-second timeout, and bounded inputs, queued work and cached results.
Results are structural-checked SVG images; no diagram SVG DOM or event
binding is inserted into the page. Unsupported, invalid, over-limit or
slow diagrams remain readable as source. Successful diagrams also show a
source disclosure. The owner can load messages and render diagrams offline
once the page and conversation are available; font layout may differ by browser.

## Agent task titles

A worker may set a task title with `dot.report` using its existing seat ID,
run ID, and request ID. Add a single plain-text `title` (up to 80 characters)
to a text report, or send `title` alone to update the sidebar without creating
a transcript bubble. Existing text-only requests are unchanged, and lifecycle
reports (Clear acknowledgement, replacement ready, resume acknowledgement)
do not accept titles. The task label persists with this seat across a reconnect
and into its archive; a fresh seat starts with its original Agent label.
Status is shown by a colored marker with a textual accessibility label.
Retry identical title content with the same request ID; a conflicting change
requires a fresh ID. Deploy the updated supervised Dots provider along with
the app and protected adapter so clients see the new tool declaration.

## Neo Personal Gateway mode

The loopback adapter optionally accepts a fifth argument, the absolute
path to its private 0600 trusted-gateway key. In that mode it refuses direct
browser or unauthenticated requests; NeoY owns the site session, checks
the app-scoped capability, and supplies the trusted local bridge header.
The adapter inserts only the Dots-scoped capability (not the central cookie
or MCP credential) into its opaque view. The local owner UI on 8982 and
the old remote mode are unchanged until an explicitly coordinated rollout.
Central mode has no Dots-specific login screen, cookie, or expiry.

With those same Rust binaries configured, run `node qa-central-adapter.mjs`
for the Chrome fixture; it uses a synthetic
ingress unless invoked by the native NeoX HTTP test with matching settings.
Combined rollout requires the native authority, owner-reviewed file policy,
and the private Markcut compatibility gate documented in NeoX. Do not
redirect production traffic using this adapter patch alone.
