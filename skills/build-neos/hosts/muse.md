# Host contract: muse (Meta Muse)

- **Identity:** Meta Muse. Seats `muse.1` .. `muse.40`. Run `/build-neos muse`
  from the trusted launcher the owner names for Muse.
- **Launcher:** the owner's Muse Main chat on muse.ai, driven through a
  WebHelm Session on the owner's working node. The composer is
  `textarea[data-hatch-composer-prehydration-input]`: fill it, then press
  Enter in a separate call (verified 2026-12-22). UNVERIFIED: one Muse chat
  per seat; side chats as separate workers.
- **Worker ID:** a launcher label such as `muse-main-chat` (verified
  2026-12-22). UNVERIFIED: a stable Muse conversation ID.
- **Private proof channel:** the message names only the proof **file path**
  on Neo master; Muse reads it with its own Neo connector (`fs`) and passes
  it only as `bindingProof`, so the value never appears in the chat or in
  the launcher's context (verified 2026-12-22: muse.1 opened this way).
- **Neo tool access:** the owner's Muse has a Neo MCP connector with Neo
  tools and files on Neo master (verified 2026-12-22).
- **Worker loop limits:** a Muse turn ends after the open; the seat then
  shows disconnected until the owner prompts Muse again. Do not keep a Muse
  turn polling while idle (see duet.md for the cost of idle polling).
- **Model API:** on. API-mode Muse seats serve the `neo/muses` model pool.
- **Legacy seats:** no.
- **Renew and recovery:** UNVERIFIED: how the launcher observes a worker's
  terminal status. Without that, no recover or renew.
- **Verify before filling:** every UNVERIFIED item above, confirmed on a real
  Muse launcher with a harmless disposable worker.
