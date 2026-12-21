# Neos host contract

A host is any launcher runtime that can spawn workers which speak the shared
`dot.report` / `dot.ask-questions` protocol. The Neos service holds no code
for any host. Each host is one file, `hosts/NAME.md`, with these
sections (the two marked optional may be left out). `NAME` is the seat prefix and the `--provider` value: lowercase
letters, digits or `-`, starting with a letter, at most 24 characters.

| Section | Must state |
|---|---|
| Identity | Product name, seat prefix, and where `/build-neos NAME` must run (the launcher). |
| Launcher | How the launcher spawns one worker and where its spawn receipt comes from. |
| Worker ID | Where the real runtime worker ID is read, and its exact shape. The service only enforces the shared charset `[A-Za-z0-9/_.:-]`, 1-240 chars; the launcher checks this shape before `bind`. |
| Private proof channel | How the proof reaches only that worker, and what must never carry it. |
| Neo tool access | How the worker reaches Neo MCP `dot.report` and `dot.ask-questions`, and how to verify that before binding. |
| Worker loop limits | Anything that limits the shared loop on this host (turn length, wake-ups, timeouts). |
| Model API | `on` or `off`: whether its seats may switch to API mode and serve the model pool `neo/NAMEs` (dot serves `neo/dots`). Default `off`. |
| Legacy seats | Whether this host owns seats saved before hosts were named (at most one host may). |
| Renew and recovery | Whether same-worker recovery and `/renew` are supported, and how terminal status is observed. |
| Go-ahead | Optional. Whether the owner's own `/build-neos NAME [POOL]` is enough to spawn up to POOL workers without asking again. |
| First-seat check | Optional. What proves the first new seat works before the rest are filled. Default: one full round trip including an owner answer. |
| Verify before filling | A checklist the launcher must pass before the first bind. Any unconfirmed fact is listed here as `UNVERIFIED:` and blocks filling until confirmed on a real launcher. |

Rules for authors: state only facts confirmed on the real host; mark the
rest `UNVERIFIED:` instead of guessing; no secrets, account names, personal
paths or hostnames; keep a contract under about 600 tokens.
