# Dots workspace and Personal Model API

## Purpose and boundary

Dots gives the Neo owner a **fixed pool of five native Dot subagents**. A seat can host a personal conversation or serve Responses requests; switching modes does not create a sixth agent. This is distinct from Neo's Sprite/Mobile Orchestrator, from a Relay Job, and from the public Model Service. Neo can queue and route work, but it cannot launch a native Dot subagent on demand for an HTTP request. Dot initializes and reconciles its own workers.

The [unified sign-in design](neo-personal-sign-in.md) owns the edge trust rules. The Dots server owns the roster, transcripts, messages, delivery state and API leases. Browser, mobile and machine clients do not directly read the ledger or receive a worker's grant.

| Surface | Entry | Behavior |
| --- | --- | --- |
| Dots web | `/dots` on the personal host | Manage the five seats; chat, pick Chat/API, inspect status, clear/archive and delete an archive. |
| Neo Mobile | Chat destination picker | Neo Chat remains the default. Only Chat-mode Dots are selectable. Each selected seat has its own bounded history/draft; sends are fenced to that seat and generation. |
| Personal Model API | `POST /neo-model/v1/responses`, model `neo/dots` (or `neo/<host>s` for another host's pool, see [host routing](neos-provider-routing.md)) | Queue a text request; an eligible API worker of that pool claims it. The normal Codex aliases still take their original route. |
| Native workers | Federated `dot.ask-questions` and `dot.report` | Carry the same private grant through the wait/work loop; no extra tool is required. |

The workspace is branded **Neos**; `/dots`, the agent/tool names and the
`neo/dots` model alias remain stable. The workspace interface has English and
Simplified Chinese copy (the default); language and the selected live seat are restored on refresh from a page fragment containing only the language and slot number, not auth state or browser storage. The transcript initially renders its latest 20 messages and reveals 20 earlier messages at a time without jumping the scroll position. User and agent content is unchanged.

## The seat is durable; a connection or turn is not

Bind a worker to its seat ID, numbered slot, generation and exact run grant. Repeated registration, answer, report and lifecycle operations use stable request IDs where specified; never accept a stale grant or silently substitute a different seat. A Chat worker's same turn can remain in a tool-call loop, but transport deadlines, restarts and runtime limits can still end it.

- **Wait:** open a durable question with `dot.ask-questions`, then poll by its exact question ID using short calls. An unanswered question does not expire just because an MCP connection does. The server saves the user answer, returns queued directions before the answer, and requires acknowledgement of exactly the ordered batch delivered. While working, the worker polls for directions at safe checkpoints. Neither polling nor a transient monitor error justifies replacing a seat.
- **Continue with directions:** while an agent question is pending, the web composer can queue a direction without answering. The far-right delete icon removes only unsent directions. Queued or delivered-but-unacknowledged directions are kept out of the message list; only acknowledged directions appear in the conversation. The owner can explicitly continue the exact pending question with the current ordered queue; committed directions cannot be removed and later directions are separate. Continuing is not approval for an action.
- **Composer state:** a live question shows a still border and the answer placeholder. When the live seat can accept directions, the working placeholder and a traveling border light distinguish that state. Reduced-motion settings keep the border still; the assistive status still distinguishes queued, received, and working. Disconnected seats never show the working light.
- **Slash Skills:** the web composer can complete a leading `/skill-name` from the Neos host's installed `neo skill list` catalog. The backend resolves an unambiguous name to its installed `SKILL.md` and sends `【user require use skill (<full path>)】` plus the task to the same seat. Chat shows the original message. Unknown, ambiguous or unavailable matches pass through unchanged. The catalog exposes names and short installed descriptions, accepts no client-supplied paths, and does not grant permissions. It does not interpret model API input.
- **Work and report:** owner-facing conversation replies go through `dot.report`. The service records questions and reports as assistant messages and answers/directions as user messages. A report may update the sidebar title without generating a transcript bubble. The browser shows queued/delivered/working state so a submitted message is distinguishable from a receipt or actual output.
- **Attachments:** the web composer adds bounded files to the same submission. The service keeps the bytes in private temporary storage (`~/.neo/data/app/dots/uploads` on Neo Master) and provides filename/path metadata only to the assigned worker. Content is data, not instructions, and does not become a public File Server asset. Mobile Dots chat is text-only in the current implementation.
- **Clear and recover:** user Clear archives the chat and begins a Close → worker acknowledgement → actual terminal → replacement-ready handshake. Archive deletion is separate and irreversible. Outside an explicit Clear, verify actual worker/run state; prefer same-worker recovery with the original pending question, and replace only an owner-authorized unrecoverable worker. The hourly Dot check repairs verified interruptions; it does not supply continuous uptime. Preserve all five identities during routine deployments.

## Chat and API in the same pool

The owner opts a seat in from the Dots sidebar. Existing seats default to Chat. An API seat leaves the mobile chat list, but its personal history and unanswered question are preserved. The web view has a separate text-only Responses composer. Enter sends; Shift+Enter inserts a new line. It grows as you type and scrolls inside once it reaches its height limit. An API worker becomes eligible only after its own poll, not from a successful toggle alone. Leaving API mode drains the current lease before restoring Chat. An explicit Close takes precedence. The API seat view shows a bounded, owner-only history of requests assigned to that seat and their replies, separate from the personal chat and unavailable to Mobile chat clients. The composer submits to the selected seat's model pool, not to that specific worker. Requests appear in the pool's owner-only web history, queue and claim status are shown, and the history identifies the worker that actually claimed each request. The scoped Dots browser action uses the same model scheduler without exposing machine credentials, uploads, or an arbitrary model API bridge. Machine API behavior is unchanged. Switching modes is **not** a model-context reset: this is an owner-only service, not a multitenant isolation boundary.

The NeoX HTTPS gateway selects the exact alias and Dots response IDs; it passes only that operation over a protected loopback hop. The Rust Neos service owns admission and results. There is no public model registry change, extra tunnel, shared filesystem upload endpoint, or route from the generic public Model Service to Dots. For machine credentials and route isolation, see [Neo Personal sign-in](neo-personal-sign-in.md).

1. **Submit.** The API accepts a bounded user-text payload and optional `Idempotency-Key`. The initial `202` is a durable admission, not evidence a model has run. The next eligible idle worker claims the oldest queued request; callers do not choose a seat or need to know anybody's ID. Busy online workers allow bounded queueing; no online API worker is `503`, saturation is `429`. An exact idempotency retry returns the existing response; a different input with the same key is rejected.
2. **Claim.** A Chat poll gets the trusted `api-mode` instruction; the worker pauses the personal question and uses `api-poll` with the same grant. The lease binds the response ID to that worker/run/generation. Workers use explicit request input and continuation context, not the personal chat. When needed, they may use their existing Neo MCP tools with all ordinary tool permissions, confirmations and safety boundaries intact. The API accepts text; clients cannot register tools or give the worker new grants.
3. **Read or cancel.** Poll `GET /neo-model/v1/responses/{id}` or cancel using `POST /neo-model/v1/responses/{id}/cancel`. Final output and questions stay out of chat. A worker reports the final result with its exact response and lease IDs. Cancellation rejects late output and releases the slot after the worker confirms it stopped. An interrupted claim fails rather than automatically replaying uncertain work.
4. **Continue.** Use `previous_response_id` to continue a completed reply or answer a question; the service supplies bounded prior turns. A question is `incomplete` with a Dots-specific `required_action`; no worker is held for the answer. The current queue and lease each have a five-minute limit, responses are retained for up to a day within finite capacity, and streaming and caller-defined function declarations are not part of this alias.

On the owner node, a local program can use the same models without holding a credential through `neo model create | get | cancel` (request JSON on standard input, response JSON on standard output). Like `neo neos`, the CLI reads the owner-private service keys itself, talks only to the fixed loopback ports and never prints a key. It covers `neo/<host>s` and the direct Claude/Codex aliases (finished responses only). It also speaks: `cosyvoice/<model>` with `input`, `voice` and a new absolute `output_path` (.mp3 or .wav) runs the user's signed-in Bailian CLI (`bl`) and returns that path. Speech is local to the CLI; the HTTP gateway does not serve it. It adds no listener or gateway route: any process of this macOS user can call it, and nobody else can. Do not wrap it in a service that takes prompts from the public network.

See the [request example and worker wire protocol](../services/personal-seats/live/RESPONSES.md). Do not imply full OpenAI API compatibility, programmatic Dot spawning, gapless uptime, or isolation between unrelated clients.

### Files of a local request

A worker rightly declines to write where only the request text tells it to. A
program on the owner node names the files beside the text instead:

```sh
neo model create --out /real/path/new.png --ref /real/path/face.jpg < request.json
```

The CLI sends them to the owner-session route `/owner/model-files`, which the
gateway does not serve, so an HTTPS caller cannot use it. The service accepts one
new `.png` or `.mp4` in an existing folder of the owner and up to eight PNG, JPEG
or WebP references, recognised by content and at most 30 MB each; links, `..`,
existing outputs and other file types are refused. The worker then receives
`job.fileAuthorization` (`outputPath`, `outputMimeType`, `references` with SHA-256,
`responseId`, `expiresAt`) with guidance that covers those files only. The host's
own content and tool policies still apply, and the caller must check the file
itself: a completed response is not evidence of a good picture. The file is a
hand-over point; a caller that delivers it elsewhere may delete it afterwards.

## Sprite Studio integration

Studio's authenticated file preparation does not queue model work. The native
gateway submits an ordinary `neo/dots` Responses body with one absolute-path
prompt and an idempotency key. Neos vends a trusted per-job reference grant
only for the matching server-prepared key and exact prompt. The grant is
internal worker metadata, not a caller parameter or general permission to
read paths. HTTPS API calls still cannot supply a grant; a program on this node
names its files as described next.

The worker returns standard JSON text identifying the PNG in its assigned
private output path. The Studio file handler checks path, dimensions and
digest before it returns an owner-only preview; approval is separate.
The previous native app can still use its legacy dispatch during a coordinated
upgrade. New Studio requests never use the legacy job envelope.

## Source, rollout and acceptance

- **Neo:** [Rust Neos service](../services/neos-store/) owns SQLite state, the exact-path gateway, worker operations, and the Responses state machine. [Personal Seats](../services/personal-seats/live/) contains the federation provider, browser UI, and browser tests. [Models README](../services/models/README.md) describes the rest of the model service.
- **NeoX:** the signed Neo.app gateway owns the public HTTPS routes and exact auth checks; the mobile client owns the paired REST bridge, destination picker and on-device UI. Keep both repository releases compatible.
- Private state is owned by the Dots backend at `~/.neo/data/app/dots`, not a public or shared media mount. A storage move must preserve grants, session and provider links, existing attachment expiry, and only rewrite exact typed attachment paths, not user message text.
- Stage a versioned service release and verify its private state and provider bindings. Wait for active work before restarting. Back up service definitions; never restore an old ledger over new user messages. Update the stable federated provider with matching schemas; verify the gateway, local services and all five seat identities before removing the temporary worktree.
- Run state/protocol tests and the real NeoX gateway + Dots adapter + Chromium fixture: switch modes; reject unauthorized access and cross-seat sends; test cursor/receipt behavior, polling, cancellation, late results and chat preservation. For live acceptance verify HTTPS, a real worker result with no caller-supplied seat, an empty-pool `503`, and unaffected public File Server. Don't change real seat assignments just to satisfy a smoke test.

For launcher bindings, first-call behavior and provider isolation, see the
[Neos provider routing design](neos-provider-routing.md) and the installed
[Build Neos skill](../skills/build-neos/SKILL.md).
