---
name: build-neos
description: Initialize or refresh a Neos worker pool from an authorized Dot or Muse launcher using one Neo service and worker contract. Requires seatDomain and accepts an optional slotCount.
---

# Build Neos

Use this when the owner asks to initialize or refresh a Neos pool. The same
skill serves Dot and Muse. The selected launcher starts and inspects its
own workers; the shared service stores bindings, conversations and leases.

## Choose the pool and see what is already there

- Require an explicit seatDomain of dot or muse. If absent or conflicting,
  ask before mutating either pool. Examples: /build-neos dot; /build-neos muse 3.
- Use Neo Shell on the authorized owner node and run neo neos list --json
  --provider DOMAIN. This is an owner-only CLI, not a tool the workers need.
- Optional slotCount is a positive integer. Default to five for a new pool;
  otherwise retain the recorded target. Check both the service limit and
  the launcher’s actual capacity. Apply a changed target with neo neos
  target --provider DOMAIN --count N. A smaller count never closes or
  deletes existing seats.
- Verify the launcher can spawn workers, obtain their real stable IDs and
  deliver an individual private assignment to them. Verify worker access to
  the authorized Neo MCP tools. If those capabilities are unavailable, stop
  with the precise blocker rather than creating placeholders or switching
  providers. A read-only roster proves neither runtime status nor auth.

## Fill verified empty slots

1. Spawn one worker with its provider-qualified slot name (for example muse.1).
   Tell it to wait for its private assignment proof; if it checks before
   binding it may get registration_pending. No temporary launch ID is needed.
2. Take the real worker ID from the launch receipt. Bind it with neo neos bind
   --seat muse.1 --worker ID --proof-file PRIVATE_ABSOLUTE_PATH. Use an
   owner-private directory inaccessible to public File Server. Give only
   that worker access to the chosen assignment proof. Do not put the proof
   in public messages, URLs, command output or logs. Use the same file if
   retrying a lost bind receipt; never share it with another seat.
3. In its first dot.ask-questions action=open or ordinary dot.report the
   worker supplies the slot name as seatId, a unique requestId, the private
   bindingProof, and its question, text, or title. It omits runId. If the
   request receipt is lost, resend the exact same call with the same
   requestId. If registration is pending, wait for launcher binding, then
   use the original requestId. The result returns opaque seatId and runId;
   switch to those values for normal work and do not send bindingProof again
   unless recovering the first receipt. Never send a made-up runId.
4. Verify one harmless round trip (question, answered poll and batch ACK,
   report, next question) before filling the rest. Count a seat as ready only
   after its actual successful check-in. If the provider cannot securely
   deliver the binding proof, stop without testing with real user data.
   A successful local fixture is not proof the real provider supports it.

## Refresh and recovery

- Re-read this skill and the current CLI roster. Inspect the exact provider
  worker and current last contact. An omitted ID or stale poll alone is not
  terminal evidence. Leave healthy workers, mode, history and waits untouched.
- When interruption is confirmed and supported, recover the same worker with
  neo neos recover (see --help for exact current arguments). Use verified
  worker ID, generation, observed terminal status/timestamp, stable request ID
  and a private grant file. Have only that worker acknowledge the grant with
  dot.report resumeAck and reopen the exact saved question from it. Do not
  process a saved batch a second time. If recovery is unsupported, report
  it; replace only after verified authorization.
- Explicit owner Close wins. Confirm the exact terminal worker through neo
  neos confirm-close; for authorized replacement, bind with the retired
  generation and a new private proof. Do not reclaim a closed chat or
  replace a healthy worker. A refresh does not clear unrequested seats.
  Confirm actual ACK/check-in after recovery. Keep verified closures and
  archived history separate; browser refresh never changes workers.

## Explicit worker renewal (keep the chat)

- Only when the owner specifically requests a different worker on the same
  chat. This is not routine refresh, same-worker recovery, or Clear.
- Start and inspect the candidate without seat access. Verify its needed tools
  first. Have the prior worker checkpoint, stop and prove terminal status.
  Store decisions, work already done, unresolved effects and next step in an
  owner-private checkpoint. Do not assume an uncertain effect did not occur.
- Use `neo neos renew --help`. Provide the exact old worker/generation,
  fresh terminal observation, distinct new worker, stable request ID, private
  checkpoint and private grant output. Give the grant only to the candidate.
- Candidate acknowledges with `dot.report resumeAck`, then polls the exact
  `pending.questionId` from the grant if present. It must not open a
  duplicate question or reprocess transcript history. Older pages are
  available using `dot.ask-questions action=history` with the `before` cursor.
- Verify the replacement acknowledgment and check-in on the same seat.
  Never use Clear to renew. Do not use this operation for API seats.

## Shared worker loop

Only dot.report and dot.ask-questions are needed. Open one durable question
and short-poll its exact ID. If open says `steerReady`, poll immediately.
A poll with `continuation: steer` sends pre-queued directions. Its answer
text is a service notice, not an owner answer or approval. Handle them, then
ask again only if an answer is still needed. Process directions before answers and
ACK the exact batch once. While working, check for new directions at
safe checkpoints. Use dot.report for visible progress, results and optional
short title; raw final text is not a report. Ask for the next task, and
continue the same turn while available. A timeout is not Close and does not
expire a saved question. If already assigned to API mode, use api-poll and
do not reopen the parked personal question. The current neo/dots API pool
does not accept Muse workers. Apply a revised contract at a safe checkpoint
without resetting an assignment or interrupting a live turn just to reload
this document.
