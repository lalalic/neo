# Host contract: duet (Claude Duet)

- **Identity:** Claude Duet. Seats `duet.1` .. `duet.40`. Run `/build-neos duet`
  in the owner's Duet chat whose Claude can start threads (the channel that
  owns the threads).
- **Launcher:** that chat starts one thread per seat with
  `start_thread_session`, titled with the slot name (`duet.2`). The thread's
  brief (`instructions`) is the worker's assignment.
- **Worker ID:** the thread's `session_id` as `list_thread_sessions` reports
  it for that thread. Use that exact form every time (bind, recover, renew).
  UNVERIFIED: whether every Duet build reports the same prefix form.
- **Private proof channel:** the thread's brief, which the owner's chat
  timeline does not show. Put the proof file path there, never the value in a
  visible reply; the worker reads it with Neo `fs`. UNVERIFIED: that no other
  thread in the same project can read that brief.
- **Neo tool access:** a Duet thread gets the owner's Neo connector, where the
  tools appear as `dot_report` and `dot_ask-questions`. Check with
  `list_thread_connectors` before starting the thread, then have the worker
  confirm both tools load.
- **Worker loop limits:** UNVERIFIED: how long one thread turn may keep a
  question open; a thread that ends its turn resumes only when woken.
- **Model API:** on. API-mode Duet seats serve the `neo/duets` model pool.
- **Legacy seats:** no.
- **Renew and recovery:** terminal status is the thread's status from
  `list_thread_sessions`. UNVERIFIED: recovery and renew on a live seat.
- **Verify before filling:** the connector check above; one disposable thread
  that receives its proof privately, binds, and completes the round trip.
