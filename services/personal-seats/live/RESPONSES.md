# Owner-only Dots Responses

In the same five-seat Dots page, switch an idle seat from **Chat** to **API**.
Existing seats start in Chat. No additional native subagents are created.
An API seat does not accept browser or phone chat; a pending personal question
and its history are retained. Switching back drains the current API lease.
The worker context is not erased, so this is for the owner, not a multitenant API.

Use the Personal model base URL and the owner's existing **Master bearer**.
Browser cookies, MCP OAuth clients and enrolled phone tokens don't authorize
this route. The ordinary Codex route and public model endpoint are unchanged.

```sh
curl "$NEO_PERSONAL_URL/neo-model/v1/responses" \
  -H "Authorization: Bearer $NEO_AUTH_TOKEN" -H 'Content-Type: application/json' \
  -H 'Idempotency-Key: unique_request_id' \
  -d '{"model":"neo/dots","input":"Summarize this note","stream":false}'
```

A 202 acknowledges queue admission, not completion. Poll
`GET /neo-model/v1/responses/{id}`; cancel with
`POST /neo-model/v1/responses/{id}/cancel` (no body). Request and response
payloads remain text-only. This endpoint does not accept tool declarations,
tool schemas, binary attachments, permissions or streaming. (A program on the
owner node can name one output file and reference pictures with
`neo model create --out/--ref`; the job then carries `fileAuthorization`.) Continue from a
finished response or answer its question using `previous_response_id` and new
user text. A
question is returned as `status: incomplete` with a Dots-specific
`required_action`. Continuation history includes up to three bounded exchanges.
A request may stay queued for at most five minutes, and an active lease has
its own five-minute limit. Completed receipts are kept up to a day, subject
to fixed queue/storage limits. Offline workers cause 503 rather than an
unbounded wait. Interrupted work is not reassigned automatically.

A native Dot worker stays in the same turn: a normal personal poll receives
`api-mode` only after the owner switches the seat. Pause the original question,
poll `dot.ask-questions` with action `api-poll` and the same private grant, and
use only the explicit input and continuation context as the task. The worker
may use Neo MCP tools it already has when that authorized task needs them;
there is no separate Dots-only tool list. A worker without the requested tool
or required permission reports the limitation. The service does not discover,
expose, register, or execute tools for the caller. Normal authorization,
safety and per-tool confirmation requirements remain in force. Callers,
continuations and tool results cannot supply new authorization. Do not
include credentials or private seat history in API output. Finish using
`dot.report` with
`api: {responseId, leaseId, kind: "completed", text}` (or `question` / `failed`).
On `api-stop` acknowledge with `kind: "stopped"` after quiescing. On
`chat-mode` resume the preserved question; explicit Close always takes
precedence. Waiting for a worker's first API poll is not readiness.
