# Provider-neutral Neos seats

One Rust service and one worker protocol serve the existing Dot pool and
future Muse workers. Neo.app remains the owner sign-in and gateway; it does
not spawn subagents. Build Neos is an installed Neo skill. Only the native
launcher spawns, lists, resumes or interrupts its provider's workers.

## First call and launcher binding

The public slot name is provider-qualified (dot.1 or muse.1). It is not a
credential. The launcher assigns that name, spawns an exact worker, and
uses the private Neo CLI to bind its real runtime ID to the seat. There is
no launch ID. The owner-authenticated Rust API persists the binding; the
worker does not invoke the roster API. Neither a retry nor a racing
launcher can overwrite an occupied binding. A binding alone is not shown
as an active conversation.

The worker's first report or question uses the slot name, a stable
requestId, and the narrowly scoped assignment proof delivered by the
launcher after binding. The opaque proof is not a second sign-in, must not
be printed or shared, and does not grant access to any other seat. If the
worker calls before bind, the service returns registration_pending without
creating a seat or transcript. The worker retries the same request after
binding. Once authorized, the service atomically creates the seat, issues
runId, records the report/question, and stores the first response. An exact
retry returns the same response even when the first receipt was lost; a
different payload is a conflict. Normal calls use the returned opaque
seatId and current runId. Rotation invalidates old run IDs and old startup
receipts. The tool names remain dot.report and dot.ask-questions.

A worker ID comes from the provider runtime, never a self-reported name
or guessed list position. The launcher can read private roster snapshots
with Neo CLI and compare the exact worker ID and current run's last
successful contact with actual runtime status. Missing inventory and
stale contact do not establish that a worker exited. An authenticated
provider that cannot securely deliver its assignment proof is unsupported
until that capability exists.

## Provider and lifecycle isolation

Provider pools share persistence and the owner UI but use disjoint slot
names and assignments. Existing five Dot seats retain IDs, numeric slots,
generation, active worker, messages, directions, questions and current
API service. Configurable targets start with five per provider. A smaller
target does not delete, close, or hide existing seats. Browser reload
cannot create or manipulate workers. Same-worker recovery uses the existing
exact-run fencing after proven interruption. Explicit owner Close wins;
closing or replacing a worker must not permit stale initial calls to
create another seat. Historical chats remain archived.

The existing neo/dots model API is Dot-only. Muse chat uses the same
contract, but does not enter that API pool. A future Muse alias needs
independent verified machine routing; do not offer it until then.
The current Neo Mobile gateway only accepts slots 1–5; its compatibility view keeps those Dot slots and does not advertise extended seats. The browser and CLI support the extended provider pools. No external provider SDK is required in Rust. Provider launch behavior is
a capability of the selected launcher, not inferred by provider name.

## Delivery and evidence

Use isolated Neo state for contract tests, migration checks and the
question/answer/report loop. Do not consume the owner's five live seats.
Use the installed Build Neos skill with WebHelm to verify a harmless
disposable Muse session if the provider can launch workers and securely
complete the same proof flow. Fixture success is not a real provider pass.
When a live check cannot run, state which capability is missing. This
change leaves personal sign-in, public files and Studio auth unchanged.


### Renew a worker without clearing its chat

In the private Dot chat, use `/renew 3` (or `/renew dot.3`). With no seat,
`/renew` asks which chat worker to replace. This is not a worker-side or
web composer command.

Renew is an explicit owner operation on one chat seat. It does not archive,
recreate, or migrate the conversation. It changes the native worker and
increments the generation, invalidating the old run. The owner can continue
to answer or queue directions on the same seat. API seats are not renewed by
this command; they can have outstanding request leases.

1. Verify the replacement worker sees its required tools without giving it
   access to the seat. Ask the outgoing worker to reach a safe checkpoint
   and record the task, decisions, effects already completed, next step,
   and relevant references. For an interrupted action, record the uncertainty
   instead of assuming it failed. Verify the previous native worker actually
   stopped; a stale heartbeat is not proof.
2. Use `neo neos renew --help` for the owner-only command. Supply the exact
   old worker and generation, its fresh terminal observation, the actual
   distinct replacement worker ID, a stable request ID, and an owner-private
   checkpoint and destination file. On an ambiguous receipt retry the
   exact same request, with a new private output path. Deliver the grant to
   only the replacement; never publish or embed it in a chat message.
3. The grant carries the checkpoint, bounded recent transcript and the exact
   unanswered or unacknowledged question. Acknowledge with `dot.report`
   `resumeAck` before polling the same question or starting work. Read older
   messages only as needed using `dot.ask-questions action=history`, passing
   each returned `before` cursor. The transcript is context, not a work queue:
   only current polls deliver new owner inputs. Never reopen the saved
   question, replay acknowledged inputs, or rerun uncertain effects blindly.
4. Verify acknowledgment and check-in. If the replacement fails to claim its
   grant, diagnose the exact worker. Never clear the seat to hide a failure.
   After the claim expires the launcher can renew again with fresh terminal
   evidence for that worker.
