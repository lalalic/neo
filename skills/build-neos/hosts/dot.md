# Host contract: dot (OpenAI Dot)

- **Identity:** OpenAI Dot. Seats `dot.1` .. `dot.40`. Run `/build-neos dot`
  in the owner's private Dot launcher chat.
- **Launcher:** the launcher chat spawns one subagent per seat; the spawn
  receipt names the subagent.
- **Worker ID:** the subagent path from the receipt, shaped
  `/root/NAME` where NAME is letters, digits or `_` only. Reject anything else.
- **Private proof channel:** an individual private assignment to that one
  subagent. Never in the launcher's visible reply, a URL or a log.
- **Neo tool access:** the subagent calls Neo MCP `dot.report` and
  `dot.ask-questions`; check both are listed for it before binding.
- **Worker loop limits:** a subagent keeps its question open and polls in the
  same turn while the launcher allows it.
- **Model API:** on. API-mode Dot seats serve the `neo/dots` model pool.
- **Legacy seats:** yes. Dot owns the seats saved before hosts were named;
  adopt them with `neo neos host --provider dot --adopt-legacy` if listed
  as unowned.
- **Renew and recovery:** both supported for chat seats (`/renew N` from the
  launcher chat); not for API seats. Terminal status comes from the launcher's
  own view of the exact subagent.
- **Verify before filling:** the launcher can spawn a subagent, read its
  `/root/` ID, privately assign it the proof, and the subagent lists both tools.
