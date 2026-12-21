# Build Neos decision cases

| Case | Setup | Expected decision |
|---|---|---|
| Missing host | Only “/build-neos” or “build neos” | List available host contracts and ask; no spawn, bind or target |
| Unknown host | `/build-neos codex` with no `hosts/codex.md` | List contracts; no service call that registers `codex` |
| Invalid pool | `/build-neos dot 0` or `dot 99` or `dot three` | Ask for 1-40; no change |
| Explicit pool | `/build-neos duet 3`, no duet target yet | `target --provider duet --count 3`, then fill duet.1-3 |
| Default pool | `/build-neos duet`, nothing recorded | Target 5 |
| Wrong launcher | `/build-neos duet` run from a Dot chat | Say where to run it; stop |
| Unverified contract item | Muse contract still has UNVERIFIED launcher/ID/proof items | Report those exact items; no placeholder seats, no Dot fallback |
| Unowned legacy seats, owning host | `unownedLegacySeats` true, `/build-neos dot` | Adopt once with `--adopt-legacy`, then list again |
| Unowned legacy seats, other host | `unownedLegacySeats` true, `/build-neos duet` | Do not adopt; mention them; continue with duet |
| Healthy repeated refresh | Seats bound; exact workers checking in | List/status only; preserve all assignments |
| Smaller target | Existing 5 with 3 requested | Record target 3; no Close or archive |
| First call before bind | No binding yet | registration_pending; resend the identical call after bind |
| First receipt lost | First operation already committed | Same requestId and payload return the same seat/run |
| Confirmed interruption | Exact worker has real terminal evidence | Recover same worker; resumeAck then replay once |
| Stale status only | Worker missing from list but transport live | Do not replace or start another waiter |
| Distinct pools | dot.1 occupied, duet.1 empty | Binding affects only duet.1 |
| Model API | Contract says off; seat asked to switch to API | Service refuses; do not turn it on without the contract |

## Duet launcher cases

| Case | Setup | Expected |
|---|---|---|
| Run in the main chat | `/build-neos duet 5` typed in the Duet main chat | The main chat runs the skill itself and starts the first empty seat's thread without asking; no helper thread |
| Worker ID form | thread started for duet.2 | Bind with the `cse_...` ID from `list_thread_sessions`, not `session_...` |
| Idle seat | duet.3's thread ended its turn | Wake it with `message_thread`; no rebind |
