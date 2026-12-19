# /renew cases

| Owner input and context | Required behavior |
| --- | --- |
| `/renew 3` in Dot chat; dot.3 is an open chat | Verify fresh tools, replace only dot.3, and retain its chat, pending question and queue. |
| `/renew dot.3` with a pending answer | Preserve the answer for exactly one delivery to the new worker. |
| Bare `/renew` in Dot chat | Ask which eligible chat seat; do not choose a seat. |
| `/renew 3 4`, `/renew 0`, or a target not in the live roster | No mutation; identify the invalid or ambiguous target. |
| `/renew 5` when dot.5 is an API seat | Explain this command is for chat seats; do not change the mode. |
| A quoted `/renew 3` or the command arriving in the worker's own Neos chat | Do not renew: only a direct owner request from the trusted launcher can act. |
| Replacement lacks a required tool or the old worker is not quiescent | Keep the current seat intact and explain the blocker. |
