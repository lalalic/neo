# Host contract: muse (Meta Muse)

- **Identity:** Meta Muse. Seats `muse.1` .. `muse.40`. Run `/build-neos muse`
  from the trusted launcher the owner names for Muse.
- **Launcher:** UNVERIFIED: how a Muse launcher starts an individual worker
  chat (in-product subagent, or a new Muse thread opened by a discovered
  WebHelm platform Action) and what its receipt contains.
- **Worker ID:** UNVERIFIED: the stable Muse worker or conversation ID and its
  shape. Until confirmed, only the shared charset applies.
- **Private proof channel:** UNVERIFIED: a channel that reaches only that
  worker. A message visible in a shared or public thread is not private.
- **Neo tool access:** a Muse chat reaches Neo through the portable Neo MCP
  client bootstrap described in the xchat-orchestrator external child
  reference, which needs the owner's own pairing approval. Verify `tools/list`
  shows `dot.report` and `dot.ask-questions` for that worker.
- **Worker loop limits:** UNVERIFIED: how long one Muse turn may poll.
- **Model API:** on. API-mode Muse seats serve the `neo/muses` model pool.
- **Legacy seats:** no.
- **Renew and recovery:** UNVERIFIED: how the launcher observes a worker's
  terminal status. Without that, no recover or renew.
- **Verify before filling:** every UNVERIFIED item above, confirmed on a real
  Muse launcher with a harmless disposable worker.
