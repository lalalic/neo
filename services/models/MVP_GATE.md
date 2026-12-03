# Mandatory Codex CLI model release gate

**Every change to the Neo Model Gateway, its release gate, or WebHelm ChatGPT transport requires all
three actual Codex CLI MVPs to pass before merging or activating the change.**
Unit/integration tests, manual `publish`/`chat_report` calls, synthetic reports,
and MCP-injected completion events DO NOT count as MVPs.

Do not create, select, or test through a dedicated **Neo Models** Tab Group.
The Gateway only accepts WebHelm Sessions from the shared `WebHelm` workspace;
leave user browser groups untouched. The gate itself does not configure workspaces.

Run on Neo Master against the exact built/restarted candidate. Prerequisites:
Codex CLI, the connected `events.publish` tool, a logged-in ChatGPT WebHelm
Session, and Python 3 (standard library only). Verify the chosen target has its own state dir.

```sh
python3 services/models/mvp-gate.py \
  --phase candidate \
  --native-binary /tmp/neo-model-candidate/neo-models \
  --base-url http://127.0.0.1:8786/v1 \
  --state-dir /tmp/neo-model-candidate/state \
  --output-dir /tmp/neo-model-candidate/mvp-evidence
```

**Fail-closed release contract:** after `candidate` outputs
`all-3-mvps-pass.json`, merge/push/reload the exact matching source. Then run:

```sh
python3 services/models/mvp-gate.py \
  --phase live \
  --native-binary "$HOME/.local/bin/neo-models" \
  --base-url http://127.0.0.1:8769/v1 \
  --state-dir "$HOME/.local/share/neo/model-gateway" \
  --output-dir /tmp/neo-model-release/live-evidence \
  --candidate-evidence /tmp/neo-model-candidate/mvp-evidence/all-3-mvps-pass.json
```

**Both** gate invocations must exit 0 and print `ALL_3_MVPS_PASS`.
An unfinished or failed live gate is a **failed release**, even if production
is responding to health checks. Roll back or fix/retest it; never mark the
change delivered. Both gates verify the source fingerprint (Gateway and
installed ChatGPT Actions) so candidate evidence cannot be reused for a
different build. Gate output is cleared before any retry, and failed runs
never leave a new pass certificate. MVP 2 uses exactly one request per Turn, with no speculative resubmission.

Test outcomes:

1. **MVP1** `codex exec -p neo`: one text and separate `reply.completed`.
2. **MVP2** `codex exec -p neo --json` followed by `codex exec -p neo --json resume <UUID>`:
   two distinct completed Turns, exactly the same Codex UUID, Gateway Session and
   ChatGPT Thread, and exactly two distinct Responses. Both processes are non-interactive.
3. **MVP3** `codex exec -p neo`: two distinct `reply.text` segments in one Turn
   with increasing sequence and a separate `reply.completed`; Codex must reach
   `turn.completed`.

The script never publishes or injects events. A test fails on absent Codex
completion, absent report, missing persisted Codex/ChatGPT Thread mapping, mismatch or timeout.
Read run-scoped authenticated response evidence from the in-memory cache and independently verify the persisted Thread mapping. Preserve each Turn's JSONL and stderr evidence. Do not persist production response journals for testing. Do not merge or mark live/verified
until all three pass on the candidate. After rollout, repeat on the live
service and verify live status before cleaning release worktrees.

### Exact Codex Thread identity (required)

No message matching is permitted. The `thread-id` HTTP header is the Codex
conversation UUID, and the persisted Gateway Session records `codexThreadId`
and `threadId` (ChatGPT). The gate checks the Codex `thread.started` event
against the saved mapping for each Turn. The second process resumes only the
first process's explicit UUID, never `--last`, and must retain both mapped IDs.
TUI startup, rendering and same-process keyboard interaction are outside this
transport release gate; test them separately if changing the TUI.
Do not use the `Neo Models` Tab Group.
