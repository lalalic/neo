# Neos service and SQLite storage

`neos-service PRIVATE_STATE_DIRECTORY PORT` is the Neos backend. It serves
the owner and worker APIs, Responses API state, and local browser assets.
The same executable accepts optional `GATEWAY_PORT GATEWAY_KEY_FILE`
arguments to serve NeoX’s existing exact-path upstream on a second loopback
listener. There is no Node HTTP process. NeoX still owns central sign-in.
The separate MCP stdio provider and browser assets are in
[Personal Seats](../personal-seats/live/); they do not write state.

The Rust listener binds IPv4 loopback. It requires an owner-private state
directory with `neos.db`, `uploads/`, and distinct existing owner/bridge keys.
It never generates or emits those keys. It is the sole writer. A clean
shutdown releases its own `live.lock`; a crash may leave the sentinel.
Do not clear it until you've confirmed the writer is stopped and checked
the state volume. Do not use port availability alone as proof.

Pending questions, exact receipts and response leases are durable even if a
worker transport drops. A disconnected seat does not prove the worker has
terminated. Never replace a worker on that signal alone.

## Verification

From the repository root, on a Mac with Chrome for the browser checks:

```sh
cargo test -p neo-neos-store --locked
cargo build -p neo-neos-store --locked --bins --examples
export NEO_DOTS_RUST_NATIVE="$PWD/target/debug/neos-service"
export NEO_DOTS_RUST_STORE="$PWD/target/debug/neos-store"
node services/personal-seats/live/qa-central-adapter.mjs
node services/personal-seats/live/qa-compose-chromium.mjs
```

The browser tests use temporary state, disposable keys and isolated Chrome
profiles. The exact NeoX gateway fixture is
`NeoPersonalBrowserTests/testNativeHTTPGateAndMachineAuthRemainSeparate`;
pass the central adapter test path as `NEO_PERSONAL_ADAPTER_QA` and use a
test-only host, not the installed production app.

## Legacy migration and rollback

The conversion utility does not open the live directory by default. Use
an owner-private snapshot with version 2 structure. Import verifies a
logical round-trip before publishing a new 0600 database and will not
overwrite a destination. Export validates SQLite integrity, does not move
attachment bytes, and refuses data beyond the legacy reader's 16 MiB limit.

```sh
neos-store check SOURCE.json
neos-store import SOURCE.json PRIVATE_DIRECTORY/neos.db
neos-store export PRIVATE_DIRECTORY/neos.db PRIVATE_DIRECTORY/rollback.json
```

The retired Node server is no longer checked into this tree. Compatibility
tests in `tests/` can compare against a separately retained exact release.
Set `NEO_DOTS_LEGACY_SERVER` to the archived absolute `server.mjs` path (the
sibling modules must be present). Pass the built importer as the first
argument and the appropriate `neos-service` or example binary as the
second where required. For example:

```sh
node services/neos-store/tests/legacy-snapshot.mjs "$NEO_DOTS_RUST_STORE"
node services/neos-store/tests/native-startup.mjs "$NEO_DOTS_RUST_STORE" "$NEO_DOTS_RUST_NATIVE"
node services/neos-store/tests/rollback-replay.mjs \
  "$NEO_DOTS_RUST_STORE" "$PWD/target/debug/examples/chat-parity"
```

Migration/rollback tests run on disposable state. For production rollback,
quiesce ingress and stop Rust before exporting its **latest** committed
snapshot. Validate that export against the retained release before starting
another writer. Never restore a pre-cutover JSON snapshot over new SQLite
writes or delete the old release as part of a source-code cleanup.
