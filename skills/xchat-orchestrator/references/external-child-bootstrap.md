# External AI child-thread bootstrap (XChat caller contract)

**When to load:** The active XChat conversation is orchestrating a child thread at a **different AI website** that needs Neo Master tools. A general-purpose chat without Neo work requires no Neo bootstrap.

## Ownership and capability selection

- The parent selects a bootstrap based on the child's actual execution, network and private storage capabilities. The portable Python client is preferred for Z.ai, Muse and other compatible platforms; do not infer capability from a provider name.
- Generic WebHelm platform Actions only create threads, submit turns, and report receipts; do not insert Neo-specific instructions into shared Actions.
- The provider's cloud browser/shell/files are **not** Neo Master. A displayed URL or submitted message is not evidence a tool ran.

| Child capability | First message | Neo transport |
| --- | --- | --- |
| Python-capable external chat (e.g. Z.ai or Muse) | bootstrap chat from https://my.neo.qili2.com/files/neo-mcp.py | MCP tools/list and tools/call over HTTPS, portable OAuth client |
| DeepSeek (GET-only chat) | bootstrap with neo.qili2.com/files/deepseek/bootstrap.md | REST GET only |

## Child handoff and verification

1. Verify the selected public bootstrap URL is reachable. Create the child using that provider’s actual new-thread Action; for Z.ai, the installed webhelm platform run z new-thread Action is supported. Discover other platform Actions before using them.
2. Send only the appropriate first message and retain the child thread identity. A retrieved file or search result is not a completed bootstrap.
3. For the Python path, the child follows neo-mcp.py’s header, uses a real Python environment, outbound HTTPS and private persistent user-isolated storage. The script creates a pairing request if needed. Ask the owner to compare the verification code with the Neo Master Mac popup and approve only a trusted client. Never approve on the owner's behalf, paste tokens, or bypass failed/denied consent. If unavailable, explain the limitation rather than inventing results.
4. For the independent DeepSeek GET-only path, follow its own bootstrap; with explicit owner authorization, issue a one-hour interactive token using neo mcp token issue on Neo Master, and supply only that short-lived token in a second private turn. Never hand off master/operator or refresh credentials. Do not substitute MCP POST for the GET-only transport.
5. Verify four actual results: nonempty remote tool discovery, a real Neo status result, the complete shell result for neo bootstrap, and the actual xchat-orchestrator/SKILL.md contents read at its discovered absolutePath via Neo. The starter explicitly selects that Skill but does not authorize a Relay Job or repository mutations. If incomplete, report the actual failed step.
6. **Only after verification**, submit the project task as new-turn on the **same verified child thread**, with selected repository/root, rules, scope, permissions, review URL and reporting route. Inspect ambiguous submission receipts before retry; never duplicate turns.

**Security:** Keep portable client credential files private; no parent token handoff for that path. Query-path tokens for DeepSeek may appear in retrieval logs; authorize disclosure only to the correct private child. Close only the caller-created WebHelm session after a verified handoff, and do not create jobs/schedules, publish, or spend money simply because bootstrap ran.
