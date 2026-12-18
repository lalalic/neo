# Neos SQLite storage migration

This is the offline Rust migration stage, not a replacement server or a
deployment instruction. Live Neos still owns its JSON as the only writer.
Use a synthetic fixture or an independently approved, quiescent private
snapshot. The converter never opens or writes the live state by default.

```sh
cargo test -p neo-neos-store --locked
cargo build -p neo-neos-store --locked
node services/neos-store/tests/legacy-snapshot.mjs "$PWD/target/debug/neos-store"
target/debug/neos-store check SOURCE.json
target/debug/neos-store import SOURCE.json PRIVATE_DIRECTORY/neos.db
target/debug/neos-store export PRIVATE_DIRECTORY/neos.db PRIVATE_DIRECTORY/rollback.json
```

The source must be a version 2 snapshot. Import validates and inserts the
snapshot in one transaction, verifies a full logical round-trip, then
publishes the completed 0600 database without replacing a file. The parent
must already be owner-private. A second import of the exact same intact
snapshot verifies and reports already imported; other snapshots or mutated
databases are refused. Noncanonical JSON formatting is not reproduced. File
references are preserved as data and never followed. The CLI outputs only
status and counts; it never prints message bodies or lease values.

Messages, questions, directions, report receipts, seats and API requests
have independent indexed rows. Per-row payloads retain current fields and
unrecognized additive fields. Seat fields such as the current pending
snapshot and root registration receipts are preserved as compatibility
metadata; do not mistake this for the final runtime mutation design.

## Cutover gate

Port the live loopback HTTP/worker behavior, owner and mobile projections,
and Responses lease transitions to this storage. Run identical black-box
requests in isolated Node and Rust instances. The baseline must be the
**actually installed Node release**, not assumed to equal Git origin:
include any deployed Studio broker path and test only fictional media.
Preserve queue leases, transcripts, modes, worker IDs, and exact question
and receipt identities; compare after restart and retry. Existing public
gateway auth and frontend remain unchanged. No dual writer, live import,
service restart, or production source switch is part of this importer.

Before a separately approved cutover, rehearse draining all five seats,
holding new owner and API operations, privately backing up the snapshot,
checking import and health, and swapping one backend only. After accepting
SQLite writes, never restore an earlier JSON snapshot over newer state:
require an exercised export/replay or forward repair before restoration.

For rollback, stop ingress and both potential writers before export. The
offline export opens SQLite read-only, checks integrity and foreign keys,
restores a consistent version 2 snapshot, and refuses to overwrite existing
state or exceed the old Node reader's 16 MiB limit. Keep uploads and their
private storage paths intact; this command does not read, copy, or move
attachment bytes or install credentials. Do not restore an old backup if
this export fails. The isolated rollback test boots a Node instance only with
fictional state, replays a Rust-written report and verifies that Node can
consume and ACK a Rust-written answer:

\`\`\`sh
node services/neos-store/tests/rollback-replay.mjs \
  "$PWD/target/debug/neos-store" "$PWD/target/debug/examples/chat-parity" \
  /path/to/a/verified/legacy/server.mjs
\`\`\`

The optional third argument selects the exact legacy release to test.

## Native worker parity slice

The internal Rust `worker` module supports durable question open, poll, and
acknowledgment, plus ordinary chat reports and title updates. SQLite commits
the question, exact ordered directions, and receipt together. API-mode,
Close/recovery and legacy blocking callers are outside this slice and have
not been switched over. The test executable deliberately has no network
listener and accepts only the local synthetic test file.

```sh
cargo build -p neo-neos-store --locked --bins --examples
node services/neos-store/tests/chat-parity.mjs \
  "$PWD/target/debug/neos-store" "$PWD/target/debug/examples/chat-parity"
```

This compares valid operations, replay, out-of-order acknowledgment, and stale
run rejection against the existing Node worker protocol. Independent random
receipt IDs are canonicalized before comparison and each backend must return
the same original receipt when retried.

The same fixture now exercises the text-only legacy owner answer and steer
mutations against a freshly opened question, including duplicate and stale
generation cases. Composer uploads, the owner gateway, and the complete
worker lifecycle and API-mode operations are not switched to Rust.

The isolated text Responses path also exercises admission, worker heartbeat
and serialized claims, exact idempotency, questions and continuation,
cancellation, terminal worker acknowledgments, and queue/lease expiration.
Run `tests/api-parity.mjs` with the same two test-binary arguments as
`tests/chat-parity.mjs`. Studio photo jobs remain disabled in the legacy
HTTP fixture. The opt-in native path and its separate tests are described below.

The synthetic-only HTTP example binds an ephemeral private loopback port with
disposable owner/worker keys. It exercises the scoped mobile list/thread,
text owner and worker operations, and text API admission and leasing. It is
not the production gateway, has no browser UI/assets, and cannot use the
installed service configuration. No live traffic should be routed to it.

```sh
node services/neos-store/tests/http-smoke.mjs \
  "$PWD/target/debug/neos-store" "$PWD/target/debug/examples/neos-http"
```

Worker registration, explicit Close, terminal confirmation, replacement,
and same-worker recovery use fenced SQLite transactions in the candidate.
The lifecycle differential fixture compares these operations against Node,
including recovery of a saved answer and rejection of an older run.

The actual Neos browser UI and Node path adapter can be tested with a
synthetic Rust server. This covers uploads, skill selection, opaque sandbox,
chat/API views, archive deletion and browser login/sign-out behavior, not
the installed NeoX gateway or production worker permissions.

```sh
b="$PWD/target/debug"
node services/neos-store/tests/lifecycle-parity.mjs "$b/neos-store" "$b/examples/chat-parity"
NEO_DOTS_RUST_HTTP="$b/examples/neos-http" NEO_DOTS_RUST_STORE="$b/neos-store" \
  node services/personal-seats/live/qa-central-adapter.mjs
NEO_DOTS_RUST_HTTP="$b/examples/neos-http" NEO_DOTS_RUST_STORE="$b/neos-store" \
  node services/personal-seats/live/qa-compose-chromium.mjs
```

The public-file and production gateway policies are unchanged. The fixture
intentionally refuses production DB names and has no production key
configuration. Before any cutover, review the native service installation,
rehearse single-writer handoff and post-write rollback on disposable state,
and verify the full current gateway contract. Do not put the fixture in a
launch agent.

## Native startup candidate

\`neos-service PRIVATE_STATE_DIRECTORY PORT\` is an **isolated integration
candidate, not a deployable replacement yet**. It requires an absolute,
owner-only directory containing a pre-imported \`neos.db\`, owner-only
\`uploads/\`, and distinct existing \`owner.key\` and \`bridge.key\`. It never
generates or emits those keys. The listener binds IPv4 loopback only. The
ordinary browser session key is regenerated on process restart.

The service shares the legacy \`live.lock\` exclusive-create sentinel. A
regular shutdown releases only its own lock. An abrupt kill intentionally
leaves the sentinel so neither backend can silently start a second writer.
Never clear a leftover sentinel without checking that both backends are
stopped and the state volume is healthy. Do not infer that a process is
gone based only on a port failing to respond.

\`\`\`sh
cargo build -p neo-neos-store --locked --bins
node services/neos-store/tests/native-startup.mjs \
  "$PWD/target/debug/neos-store" "$PWD/target/debug/neos-service" \
  /path/to/a/verified/legacy/server.mjs
\`\`\`

This uses disposable keys and state and verifies both directions of writer
exclusion against Node, invalid key permissions, exact question replay,
new browser sessions across a clean restart, and fail-closed behavior after
an abrupt termination. Startup restores pending identities and marks lost
transports disconnected. An authenticated read or operation expires stale
startup grants, reconciles API leases, and never expires a durable question.
Restart and expired-grant handling are compared against the installed Node
release. The exact NeoX gateway and Chromium browser gates passed in isolation.
Do not reuse this command on the production directory as a deployment.

## Private local Studio

The native candidate includes an opt-in local Studio broker. It uses the
same exact seat/run/generation and response lease for worker assignments.
Its data file paths are neither public URLs nor ordinary text-model inputs
or continuation context. Only the authenticated same-origin owner endpoint
may enqueue a selected still, preview a verified staged result, cancel, or
approve an exact artifact ID and checksum. Restart discards unavailable
media scope and cancels orphaned work. Approval is scoped to 2D; this code
does not transfer source files to any provider, generate an image, or
start a 3D operation.

```sh
node services/neos-store/tests/local-studio-service.mjs \
  "$PWD/target/debug/neos-store" "$PWD/target/debug/neos-service"
```

The harness uses disposable keys, fabricated image data and a temporary
directory. It toggles `NEOS_ENABLE_LOCAL_STUDIO=1` only for its isolated
listener. This is not an instruction to activate the broker in production.

## Older worker question calls

The isolated service now accepts the legacy request shape with no \`action\`.
A validated historical \`waitMs\` is a transport hint, not a data deadline.
The active HTTP request is parked while the listener continues serving
other workers and the owner. Exact replays recover a saved result without
appending a second question. Clean process shutdown sends a disconnected
receipt and the same worker can retry the same saved question after restart.

The installed Node differential fixture checks two overlapping legacy
questions, reverse answer order, rejection of a simultaneous duplicate,
no expiry from \`waitMs\`, and exact replay. It also checks a Rust-only
clean restart during an unanswered legacy request.

\`\`\`sh
node services/neos-store/tests/legacy-waiter.mjs \
  "$PWD/target/debug/neos-store" "$PWD/target/debug/neos-service" \
  /path/to/a/verified/legacy/server.mjs
\`\`\`

The native listener uses cancellation-aware HTTP/1 on loopback. Opening
a request parks a bounded response channel, not a database transaction.
Silent client loss detaches only that connection, and the exact current
seat/run/question becomes disconnected without invalidating the saved
question. The installed Node differential test drops an actual TCP client,
then saves and replays an answer against the same question. The independent
tiny_http parity example is still fixture-only and is not the native
transport. Native request reads have a bounded body size, concurrency and
transport deadline; these do not set a deadline on questions.

Native slash Skill resolution uses a trusted local \`neo skill list\`
command from the service environment, fixed arguments, bounded output and
execution time, and short-lived cache. Registry failures or unresolved
names leave the submitted text unchanged. Owner listing exposes only name
and short description. A full Skill path is passed only to the authorized
worker. The native startup fixture verifies ambiguity rejection and safe
owner-to-worker delivery using a local fixture registry.

## Native gateway and browser parity

Pass \`NEO_DOTS_RUST_NATIVE\` and \`NEO_DOTS_RUST_STORE\` as absolute paths
to the built binaries. The central and composer browser fixtures create
new private state, disposable keys and ephemeral loopback listeners. For
the exact native gateway test, use the NeoX
\`NeoPersonalBrowserTests/testNativeHTTPGateAndMachineAuthRemainSeparate\`
fixture and set \`NEO_PERSONAL_ADAPTER_QA\` to the central test script.
Use a test-only host without the production menu app delegate. The gateway
sources themselves were unchanged at the installed baseline
\`1e3f294b6664caec47031c10474e61b465583c7c\`. No test opens the installed
app, live workers, or the live state directory.

This tests native browser sign-in and reload, paired mobile routing,
owner-only model admission and lease handling, separation from chat
history, and the real browser timeline. The separate composer test covers
Markdown, Mermaid, upload lifetime and removal, keyboard input and
steering on this same Rust binary.

## Local Sprite file-stage port

\`studio_files\` validates the existing normalized-PNG dimensions and caps,
stages a new owner-private source, and pins the assigned inode, length and
digest. A local result must be a different PNG from the exact server-selected
output path; symlinks, hard links, replacements, and changed bytes are
rejected. Expiry deletes only untracked generated names in the designated
private directories. The filesystem boundary is tested with synthetic
headers and the installed Node broker's six synthetic reference tests pass.

This is file staging only. It is not yet wired into the SQLite queue,
worker leases, owner approval routes or runtime cleanup. It performs no
model call, hosted file handoff, or transfer and is not a deployment.

## Cutover review checklist

This is a review checklist, not a deploy command. Keep the installed Node
release and the original snapshot until a separate cutover is approved and
verified. Do not expose any debug binaries or unpublished file routes.

1. Pin the exact installed Node and NeoX gateway versions. Verify that
   the release build and launch configuration bind only the existing
   private loopback address, run as the same dedicated account, and
   preserve existing protected and public routes separately.
2. In a maintenance window first quiesce both ingress paths, drain open API
   leases and unapproved Studio jobs, and stop the sole writer cleanly.
   Pending questions and acknowledged answers remain durable; they do not
   need to be deleted. Do not start a second writer or clear a stale lock
   based only on port availability.
3. Check the stopped JSON snapshot, preserve an owner-private backup, import
   to a new owner-private database, and compare exact logical export and
   counts before admitting writes. Do not proceed if the installed Node
   version cannot consume the post-write rollback format at the current
   data size.
4. Start Rust in the approved environment. Verify service identity and
   browser, mobile and worker health before opening ingress. While ingress
   is closed do not create duplicate seat waits to simulate continuity.
   Verify that same-run workers resume their saved pending questions.
5. If rollback is needed after any accepted writes, stop and quiesce Rust
   first. Export its latest committed snapshot, check round-trip and private
   permissions, then give the verified snapshot to the original Node release.
   Never point Node at the pre-cutover JSON after Rust has accepted writes.
   If the fresh export is not compatible, keep writes closed and investigate.
