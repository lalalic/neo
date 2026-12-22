# Host contract: duet (Claude Duet)

- **Identity:** Claude Duet. Seats `duet.1` .. `duet.40`. Run `/build-neos duet`
  in the owner's Duet **main chat** (the coordinator session) and run it
  there yourself. Never hand the run to a thread: a thread cannot start
  threads, so it can only stop and ask.
- **Go-ahead:** the owner's own `/build-neos duet [POOL]` message is the
  owner's yes to start up to POOL worker threads and bind them. Do not ask
  again before starting them; say in the report that each live seat is a
  thread that uses the owner's Claude usage whenever it is awake.
- **Launcher:** the main chat starts one thread per empty slot with
  `start_thread_session`, titled with the slot name (`duet.2`). The thread's
  brief (`instructions`) is the worker's assignment: its slot, the proof file
  path, and the worker loop below.
- **Worker ID:** the thread's `session_id` exactly as `list_thread_sessions`
  reports it for that thread, which is the `cse_...` form (verified
  2026-12-21). Not the `session_...` form a thread sees for itself. Use the
  same form for bind, recover, confirm-close and renew.
- **Private proof channel:** the thread's brief, which the owner's timeline
  does not show. Put the proof **file path** there (owner-private directory,
  for example `~/.neo/data/app/dots-remote/proofs/duet.2-<random>`), never
  the value; the worker reads it with Neo `fs` and passes it only as
  `bindingProof`. If a permission check refuses the worker's read, the seat
  is blocked: report that, do not route the value another way.
- **Neo tool access:** a Duet thread gets the owner's Neo connector, where the
  tools appear as `dot_report` and `dot_ask-questions` (verified 2026-12-21).
  Confirm with `list_thread_connectors` before the first start.
- **Worker loop limits:** a Duet seat must not stay awake while idle. Every
  poll re-reads the whole thread, so an idle 20-second poll loop cost about
  $6-11 per seat per hour (measured 2026-12-22: four idle seats used about
  $500 overnight). A seat opens its question, then ends its turn. It wakes
  only when the main chat sends `message_thread` ("resume your Neos seat
  loop"), polls briefly, does the work, reports, and ends its turn again.
  Its run is durable, so no rebind is needed. Never start Duet seats to
  wait around for owner answers or model API requests.
- **Model API:** on. API-mode Duet seats serve the `neo/duets` model pool
  (verified 2026-12-21: create, claim, report, completed).
- **Legacy seats:** no.
- **Renew and recovery:** a seat whose thread is idle is woken as above. A
  thread that is archived or failed (`list_thread_sessions` status) is a
  terminal observation for `confirm-close` or `recover`. UNVERIFIED: recover
  and renew on a live Duet seat.
- **First-seat check:** the first new seat counts as ready when its first
  `open` succeeds and `neo neos list --provider duet` shows it `waiting` with
  a fresh contact. The owner's first answer on `/dots` is the round trip; do
  not wait for it before filling the rest.
- **Verify before filling:** `list_thread_connectors` lists the Neo
  connector, and the first-seat check passes on the first slot started.
