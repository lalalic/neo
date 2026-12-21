---
name: build-neos
description: Build or refresh a Neos worker pool for any launcher host described by a host contract (dot, muse, duet, ...). Command /build-neos HOST [POOL]; HOST is required, POOL is an optional seat count 1-40.
---

# Build Neos

Use when the owner asks to build, fill or refresh a Neos pool, for example
`/build-neos duet` or `/build-neos dot 3`. The Neos service is host-neutral:
it knows a host only as a registered name. Everything a host does
differently lives in its **host contract**, `hosts/HOST.md` beside this file,
which follows [hosts/CONTRACT.md](hosts/CONTRACT.md). There is no host code
to change; a new host needs only a new contract.

## Parse and load

1. Take `HOST` and optional `POOL` from the owner's own command. If HOST is
   missing, or `hosts/HOST.md` does not exist, list the available contracts
   and ask; change nothing. POOL must be an integer 1-40; otherwise ask.
2. Read the host contract. Run this skill only from the launcher that the
   contract names, and run it there yourself: do not hand the run to a
   helper that cannot spawn workers. Anywhere else, say where to run it and
   stop. The owner's own command is the go-ahead to spawn up to POOL
   workers when the contract's **Go-ahead** says so; then do not ask again.
3. On the owner node, through Neo Shell, run
   `neo neos list --provider HOST --json`. This owner-only CLI is not a worker
   tool. Note `targets`, `modelApi`, `unownedLegacySeats` and the seats.

## Prepare the host

- If `unownedLegacySeats` is true and the contract says the host owns the
  seats saved before hosts were named, run
  `neo neos host --provider HOST --adopt-legacy` once. Never adopt for any
  other host. Otherwise leave them alone and mention them.
- Apply the contract's model API rule with
  `neo neos host --provider HOST --model-api on|off` only when it differs.
  With it on, seats the owner switches to API mode serve the Responses
  model `neo/HOSTs` (`neo/dots`, `neo/duets`); off leaves seats chat-only.
- Pool size: POOL if given; else the recorded target; else 5. Apply a change
  with `neo neos target --provider HOST --count N` (this also registers a new
  host). A smaller count never closes, renews or deletes existing seats.
  Check that the launcher can actually run that many workers.
- Run every check in the contract's **Verify before filling** section. If any
  item is unverified or fails, stop with that exact blocker. Do not create
  placeholders, switch hosts, or fall back to another host.

## Fill verified empty slots

Fill `HOST.1` .. `HOST.N` that have no live worker, one at a time:

1. Spawn one worker as the contract says, named with its slot (`HOST.2`).
   Tell it to wait for its private assignment proof.
2. Take the real worker ID from the launcher's receipt, never from the
   worker's own words or a list position, and check its contract shape.
   Bind it: `neo neos bind --seat HOST.2 --worker ID --proof-file PATH`, with
   PATH in an owner-private directory that no public file server serves.
   On a lost bind receipt, retry with the same file. Never reuse a proof
   file for another seat.
3. Deliver the proof to that worker only, by the contract's private channel.
   Never put it in public messages, URLs, logs or command output.
4. The worker's first `dot.report` or `dot.ask-questions action=open` sends
   the slot name as `seatId`, a unique `requestId`, the `bindingProof` and its
   text or question, without `runId`. `registration_pending` means wait for
   the bind and resend the identical call. Afterwards it uses the returned
   opaque `seatId` and `runId` only.
5. Pass the contract's **First-seat check** on the first new seat before
   filling more. Without one, prove a harmless round trip (question, owner
   answer, poll and batch ACK, report, next question). Count a seat as ready
   only after its real check-in. Fixture success is not a real host pass.

## Refresh and recovery

- Re-read the contract and roster. Leave healthy workers, modes, history and
  waits alone. A missing ID or stale contact is not proof a worker ended.
- After proven interruption, recover the same worker with `neo neos recover`
  (see `--help`): verified worker ID, generation, fresh terminal observation,
  stable request ID and a private grant file delivered only to that worker,
  which acknowledges with `dot.report resumeAck` and reopens its saved
  question. Never reprocess a saved batch.
- Explicit owner Close wins. Confirm the exact terminal worker with
  `neo neos confirm-close`; replace only on authorization, binding with the
  retired generation and a new proof.
- Keeping the chat with a different worker is the `renew` skill, not this.

## Shared worker loop (every host)

Workers use only `dot.report` and `dot.ask-questions`. Open one durable
question and short-poll its exact ID; process queued directions before
answers and ACK the exact batch once; check for directions at safe
checkpoints; report progress and results with `dot.report` (raw final text
is not a report); then ask for the next task. A timeout is not Close. An API
mode seat uses `api-poll` and does not reopen its parked question. Apply a
revised contract at a safe checkpoint, never mid-turn.

## Report

Say which seats are ready, which were already healthy, and each blocker with
the contract item it came from.
