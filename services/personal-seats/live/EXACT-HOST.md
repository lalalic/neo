# Exact-host Dots (staged; replaces the separate-host proposal)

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
