# Unified Neo Personal sign-in

## Goal

One owner-browser login on the canonical **Neo Personal HTTPS host** serves Dots and Dashboard. Neo.app's gateway is the identity and route-authorization boundary. Apps receive only the proof they need; a new protected app integrates at this gateway rather than implementing its own password, token mint, cookies or login screen. Sharing a domain does **not** automatically make a route private, and does not make public files owner-authenticated.

## Sign-in flow

1. An unsigned browser navigation to a protected Dots or Dashboard page goes to `/personal/login`. The gateway accepts only an allowed local return destination. The first-party sign-in page has no JavaScript, external assets, or app-owned login state.
2. Choose **Get A Sign-In Code** in the unlocked Neo.app menu on the paired Master. The local macOS desktop session is the trust boundary; no extra Mac password prompt is expected. The existing local CLI issuer remains a fallback. A paired Neo Mobile client with runtime 9 can request the same code using **Connector → Actions → Get A Sign-In Code**. The gateway validates the active, explicitly approved device grant, not just a generic MCP OAuth token. Older grants without the device marker must pair again for this action. The mobile path is implemented; physical delivery depends on the installed app version.
3. Enter the code in the browser. The six-digit ticket is single-use, lasts two minutes, and is replaced by a new one. The gateway checks a protected verifier, throttles attempts and locks a code after five failed guesses. The code never signs the browser in by itself until redeemed at the canonical host. Do not put codes or grants in URLs, logs, public files, or MCP tool output.
4. The gateway issues a host-only `__Host-NeoPersonal` cookie with `Secure`, `HttpOnly`, `SameSite=Lax`, and `Path=/`. It stores a server-side session digest and validates against the server ledger. The effective session lasts **30 days of inactivity**; top-level navigation and accepted owner write authorization renew it, with hourly write throttling. Passive polling does not renew it. The longer 365-day cookie envelope is not authorization after ledger expiry. Sign out revokes the shared server session across both browser apps; an old derived proof stops working.

Neo Mobile's JavaScript calls the common authenticated REST action (currently `POST /mobile/actions/get-code`) through the existing native bridge. Swift uses the paired HTTPS destination and native credentials without releasing a bearer to JS. The bridge accepts approved relative actions, not arbitrary hosts, headers or redirects. Future supported server-backed actions can ship via backend/OTA after the shared native runtime is installed. The retained legacy mobile code route does not broaden authorization.

## Route and credential boundaries

| Surface | Accepted proof | Guardrail |
| --- | --- | --- |
| Dots browser | Shared session for navigation; scoped Dots capability for exact app calls | Opaque sandboxed page. Browser requests omit cookies, use an in-memory proof, and require exact route/origin. No ambient same-origin access or sibling frames. |
| Dashboard/Relay browser | Shared session plus separate Dashboard proof/CSRF for writes | Authorized routes only; Dashboard proof is not a Dots proof. |
| Mobile actions | Explicit live Neo Mobile pairing and device binding | App bearer never becomes an owner cookie. The code action issues only a ticket; Dots chat is separately scoped. |
| Owner Dots model alias | Master owner bearer, exact Personal HTTPS route, machine caller | Reject cookies, Dots browser capability and ordinary MCP/mobile grants. The gateway does not forward the external bearer to the Node Dots service. |
| MCP, standard Personal Model API and OTA | Their own existing auth or signing contracts | No browser-to-machine credential promotion; their legacy routes stay independent. |
| Public File Server and public Markcut previews | Existing anonymous publishing rules | Keep current share visibility, files, listings and playback; public content is not trusted app code. |

## Public files stay public, not privileged

The owner selected `existing-public` exposure. Do not put existing File Server URLs behind sign-in or change listing, range, seeking and embedding behavior. HTML/SVG and other active file responses are isolated under the gateway's sandbox without same-origin privileges. File responses cannot set owner cookies or expand service-worker scope. A public sibling is not allowed to access Dots state, Dashboard authorization, or the machine API. Inspect both Rust sidecar and Swift fallback response paths. Protected private Markcut dependency-graph playback is a separate design and not enabled by shared sign-in.

## Integration and verification

- **NeoX owns the implementation:** the Personal browser gateway, secure sign-in page, OTP issuer, browser session ledger, protected mobile REST and native Mac code menu. See the NeoX runbook `mac/NeoY/docs/neo-personal-browser-login.md` for the gateway/file isolation details and deployment evidence. **Neo** owns protected service contracts and the Dots adapter on loopback. Keep service backends off public listeners and use the existing Personal tunnel.
- Integrate each new app as an explicit protected route with minimal scoped proof, CSRF/Origin checks appropriate to its surface, and a fixed upstream. Never hand the common cookie, owner token, or private bridge credential to app scripts. Fail closed when the private trust configuration is invalid.
- Before cutover, verify one real browser sign-in reaches Dots and Dashboard, persists across browser reopening and gateway restart, and revokes both on sign-out. Test expired, replayed and guessed codes, non-owner and wrong-device grants, direct upstream denial, hostile sibling/worker behavior, and public File Server/Markcut links and ranges. Check mobile code issuance on an actual paired build separately from simulator verification. Roll back route/config without overwriting current user sessions or chat records.

Related: [Dots workspace and API](dots-and-model-api.md), [architecture boundaries](architecture-boundaries.md).
