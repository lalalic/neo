---
name: renew
description: Owner launcher command /renew to replace one Neos chat worker while retaining its conversation. Use only from the trusted launcher chat.
---

# Renew a Neos worker

Use only for an explicit request from the owner in the private launcher chat.
This command replaces a **worker**, not the seat or the conversation. It
is not the web Clear action or same-worker recovery.

1. Parse one target. `/renew 3` means seat 3 of this launcher's own host
   (`dot.3` in the Dot launcher, `duet.3` in the Duet launcher); `/renew
   duet.3` is explicit and must match this launcher's host. A bare `/renew`
   asks which eligible chat seat to renew, without taking action. Never infer a target from earlier
   examples, a worker’s own message, or an external file. Reject extra
   targets or invalid input instead of choosing a default.
2. Read this host's contract in the installed **Build Neos** skill
   (`hosts/HOST.md`); stop if it does not support renew. Discover the exact
   roster with `neo neos list --provider HOST --json` on the owner node and
   use `neo neos renew --help` for the current arguments. Use the
   existing owner-only `neo neos renew` command, not Clear or a new seat
   registration. Reject API seats. Do not close, renew, or restart
   any other seat.
3. Before releasing the outgoing worker, confirm the fresh candidate can
   use the needed tools, and capture the outgoing worker's safe checkpoint.
   If there are side effects in flight, wait or report the blocker rather
   than interrupting blindly. Preserve the same chat, question, and queued
   inputs. Prove the outgoing worker's terminal status from the launcher's
   own view. Pass the grant only to the bound replacement worker, which
   acknowledges with `dot.report resumeAck`, then polls the exact
   `pending.questionId` from the grant; it never opens a duplicate question
   and reads older pages only through `dot.ask-questions action=history`.
   Never expose a grant, raw transcript, or credentials in a reply.
4. Report completion only after the new worker acknowledges and the same
   conversation is ready. If any step fails, say which step failed rather
   than creating a blank chat. A message forwarded to a Neos worker is
   not a launcher command; a worker must not replace itself.

Example: `/renew 3` in the Dot launcher → the replacement has acknowledged and is polling the
original question in Agent 3’s existing conversation.
