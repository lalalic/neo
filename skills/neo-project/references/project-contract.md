# Project Structure, Agents and Artifacts

This is the detailed domain-project contract linked from [Neo Project](../SKILL.md).


Create thin Neo projects. The project owns domain intent, Graph, Agent and Artifact contracts. Agents Relay owns Job/Task/Review lifecycle, routing, leases and recovery. Shared Neo skills own reusable capabilities. Never duplicate these runtimes inside a project. For the local-Git-only Relay CLI, Job IDs, and optional post-completion remote delivery, follow the [Run Contract](run-contract.md); never pass removed GitHub/PR options. For optional human Preview, the project owns media generation, delivery and revision-binding instructions while Relay owns only the generic `review.interactive.begin/wait/ready/fail/abort` lifecycle and `task.interactive_decision` acceptance. `task.interactive_waiting` uses the host-neutral `interactive-review` event component; no project may require a Relay Markcut/Neo Preview adapter.

## Standard project structure

```text
<project>/
├── README.md                # human overview, refers to graph.mmd
├── AGENTS.md                # developer/maintenance instructions; not DAG runtime
├── graph.mmd                # single canonical normal-stage topology
├── agents/                  # project-only *.agent.md, optional
├── contracts/               # domain contracts and reusable JSON Schemas, optional
├── config/                  # reusable non-secret configuration, optional
├── templates/               # reusable project templates, optional
├── lib/                     # reusable project code, optional
├── scripts/                 # executable project entrypoints, optional
├── neo-project              # optional executable lifecycle entrypoint
├── setup/bootstrap.md       # optional interactive setup agent instructions
└── runs/                    # ignored, private durable execution artifacts
```

Do not create empty directories. Shared Agents, contracts and skills must be referenced, not copied. All actual execution inputs, intermediate files, versions, generated media, reviews, receipts and private state go under `runs/<YYYY-MM-DD[-slug]>/`, or `runs/<series-name>/<YYYY-MM-DD[-slug]>/` for series. Keep secrets and user content out of tracked files. Run-producing work uses the canonical project directory, never a temporary Git worktree. No project may depend on another project's `runs/`. When a project opts into `neo project run` versioning, provide `run-template/.gitignore`; the Run owns a private nested local Git repository, but human Preview never creates a Git commit or tag. See [Neo Project Run Contract](run-contract.md#local-run-git-versioning) for excluded media and versioning boundaries.

## DAG-first Agent development and optimization

Build a canonical Graph by defining the domain outcome, Agents and responsibilities, Tasks, internal workflows, handoffs and measurable **Exit Gates**. Evolve from model-backed Agents to tested scripts, then to verified full-stage Shortcuts where deterministic execution can replace the LLM. Inspect actual Relay **JEL** to reduce avoidable Troubleshooter cycles, latency and bottlenecks. Use project-local **Agent Evals** to improve the prompts and judgments that remain model-owned. The authoritative iterative workflow is [DAG → Agent → Script → Shortcut](../recipes/dag-agent-evolution.md). This is not a second scheduler, prototype-state machine or automatic promotion policy.

## Canonical Graph

The sole normal-stage DAG is `<project>/graph.mmd`. README, AGENTS, Planner and examples **refer to that file**; they must not separately maintain stage arrays or copy its edges.

Use the currently supported Relay `parseAgentGraph` subset: one `flowchart TD|TB|LR|RL` header, declarations `node[agent:agent-name]`, edges `node --> node`, and optional `%%` comments. Do not add YAML frontmatter or richer Mermaid labels unless the parser actually supports them.

```mermaid
flowchart TD
    vision[agent:visioner] --> direction[agent:director]
    direction --> edit[agent:editor]
    edit --> produce[agent:producer]
```

The Graph creates one durable **Coordinator** Task and one durable Agent Task
per dependency-ready DAG node. No initial Planner is required. Each Agent
uses the ordinary Relay Task lifecycle, including Script/Model execution,
Review, Retry, Failure and Recovery. On a completed node, the Reconciler
immediately starts dependency-ready successor nodes when Worker capacity
exists, with concurrent dispatch for independent branches. The transient
QUEUED status remains durable for recovery, not for waiting through the next
global Job scheduler scan. For immediate execution with terminal event streaming,
use `neo project run --project NAME --path ABS_RUN --foreground` (or `--url`
for URL projects); it forwards to the ordinary Relay `job run --foreground`. Normal Final Review and Merge policy are unaffected
by this start point.

Keep `parentTaskId` (semantic ownership) separate from `dependencies` (execution order). An Episode can have its own Root Task with Stage children; Visioner is not automatically the Episode Root. A Final Review Task needs no parent and references the Job/immutable reviewed artifact. Troubleshoot/revisions are dynamic Tasks outside the normal Graph. Pin the Graph version/hash in execution context when mid-run edits would change semantics.

## Shared specialist Agent Pool

Every Neo Project requires the Neo-owned [agency-agents](../../agency-agents/SKILL.md) Skill as its specialist Agent Pool selection capability. Discover the actual role library at selection time; load individual roles only when relevant, not as global Skills.

Keep domain-owned project Agents. When selecting an Agency Agents specialist, create a thin `<project>/agents/<name>.agent.md` with an absolute `extends` path to that role's SKILL.md and only project-specific overrides. Reference the local Agent name in graph.mmd. Do not clone the full persona or add the 283 roles to Relay discovery.

The local Agent is the Relay-visible identity. Relay reads and merges the explicit absolute base using existing `extends`, `mode` and `sections` behavior, without Agency Agents discovery. Confirm source readability and PromptBuilder output; fail clearly for an invalid or missing base.

Load only the selected specialist definition per task. Project artifact contracts, approvals, safety requirements and Relay scheduling/events override generic persona advice. Agency Agents provides expertise, not a new scheduler or permission source. Eval cases should cover matching, domain separation, missing-profile fallback, compatibility and prompt size.

### Stable Agent role identity across Neo Projects

Name the same responsibility consistently across Projects: `director` owns creative direction, audience promise, story angle and Hook; `editor` owns actual editing; `publisher` owns permission-gated release; `analyst` owns measurement; and `market` owns independent market/audience assessment, not creative direction. Select existing Agency Agents expertise with `extends` rather than inventing a new generic persona or renaming the same role `strategist` in another Project.

Use the **unprefixed role name** when it has one prompt/contract in a Project. **Only when two named DAGs in the same Project use the same base role with different prompts or contracts**, qualify each local Agent as `<dag>-<role>` (for example, `growth-director` and `promotion-director`). Do not add prefixes to unrelated roles or to distinguish Projects; DAG labels are local implementation scope, not different professions. Keep `graph.mmd`, `agents/<name>.agent.md` frontmatter, Script/Shortcut resolution, review-stage keys and evals aligned. Preserve old Agent identities only for pre-existing pinned Jobs and review history during a rename; do not change artifact names or ownership merely to rename a role.

### Project-owned source presets

A `neo project run --source NAME` flag is a reusable selector, **not** an XHS or any platform-specific core feature. Project `project.run.json` owns `sources.<name> = {dag, config, runFile}` and chooses its discovery-enabled DAG; the config JSON is staged privately under the Run using the project-declared `runFile`. The first Agent owns actual source research and evidence, and cannot infer rights or publishing approval. Validate the chosen config/path before any Run creation or Relay dispatch. Never add project-specific names to Neo's CLI parser; never change an existing bound Run's source. See [Run contract](run-contract.md).

### Reusable media roles and craft reasoning

Neo's shared `agents/visioner.agent.md`, `agents/editor.agent.md` and `agents/publisher.agent.md` define the three media roles. Project-local variants **extend the corresponding shared Agent** (`extends: shared/visioner`, `extends: shared/editor`, `extends: shared/publisher`), preserving their local name, domain-specific artifacts, rights and permissions. Do not copy the base prompt into each Project, or confuse software `release` with video/content `publisher`. A project may select other Agency Agents expertise for its own domain, but the shared Neo Editor owns universal film-editing duties.

A video Editor **actually edits**: choose source-grounded shots, sequence/length, transitions where motivated, cinematic shot-to-shot meaning, sound-to-picture relationship, authored scripts when the stages are merged, render and playback QA. For newly authored media, record concise observable reasons in the executable Markcut `video.md` using `instruction-timeline`, `instruction-shot`, `instruction-picture`, `instruction-sound`, and `instruction-text`; use native trim/rate/duration and inline source provenance. Demonstrate the baseline timeline before craft refinements and verify the actual affected picture and sound. This is inspectable editorial evidence, **not private model chain-of-thought**. Follow the installed Markcut Skill and project-specific source-evidence contract; do not author a parallel decision sidecar. Preserve historical Run files unchanged. Never invent source references to satisfy a gate. Validate actual playable video and soundtrack and honor project authorization gates. Shared Publisher checks permission and platform result separately from Editor Review.

## Agent manifest

Create `agents/<name>.agent.md` for a project-specific stage. Name it exactly as referenced by `node[agent:<name>]` in the canonical `graph.mmd`. The installed `agents-relay` Skill's `contracts/agent-contract.md` is authoritative for frontmatter, inheritance, Contract loading and PromptBuilder; do not maintain a second schema here.

### What belongs where

| Location | Responsibility |
| --- | --- |
| `AGENTS.md` | Developer and maintenance instructions for changing the project. Not the DAG's business rules or artifact handoff. |
| `graph.mmd` | Stage order and dependencies only. |
| `agents/<name>.agent.md` | Role, exact domain files to read and when, semantic inputs/outputs, allowed changes, validation and observable Exit Gate. |
| `contracts/` | Shared domain rules, artifact definitions and schemas. Reference once; do not paste copies into every role. |
| Task assignment | Canonical project binding, resolved product/shared data and private Run paths, selected IDs, input revision, permissions and expected output for this execution. |

DAG Stage Agents must not declare or inherit developer `AGENTS.md` as runtime Context. Omit `contexts` when the parent has none; use `contexts: []` to clear inherited directory Context for a DAG role. Verify the **effective** manifest, not just the local file. This does not change Relay Implementation and Planner's explicit development Context. `contexts` is not a general Markdown include list. Relay `contracts` entries are on-demand references, not startup injection; use only supported reference syntax. For project-domain Markdown, instruct the Agent in its role body to read the exact project-relative file before acting. Where a rule must be enforced, validate it in the project handoff/Shortcut or reviewer gate rather than relying on a prompt alone. Required Skills go in `required_skills` by installed name, not file path.

### Minimal authoring example

Example from a Market-style project; its paths and artifacts are project-specific, not universal Neo directories:

```markdown
---
name: capture
description: Produce verified reusable Capture material for the selected ID
type: worker
required_skills: [markcut]
inputs: [capture-plan]
outputs: [capture-evidence]
---

# Capture

Before acting, read `contracts/product-workspace.md` and
`contracts/capture-library.md` from the bound project root. Use the
Task's resolved shared .market directory, private Run, Capture ID and
authorized scope; stop if a required binding or contract is missing.

Preserve the Director-owned proof. Work only on the selected Capture.
The editable Markcut document and its reusable sources belong in the
project's established .market library. The Run holds attempt evidence
and temporary exports; an MP4 alone is not the Capture artifact.

Exit Gate: the Markcut document resolves its original sources and
passes the project checks for track integrity and observable viewer
proof; the library index matches the accepted document. If not, report
the missing proof and do not mark it VERIFIED.
```

`type`, `inputs` and `outputs` describe domain handoffs; they do not load files, select the parent, grant permissions or establish acceptance. Use supported `extends`/`mode`/`sections` for real role reuse and keep local overrides thin. Relay owns `reviewers`, Task overrides and Worker lifecycle. A Relay Job Task still receives Worker execution Contracts regardless of Agent inheritance.

Follow the Relay Agent Definition and Worker Self-Review Contracts for declared reviewers. They are Agent-owned independent reviews within the same Task, not Graph nodes or durable Review Tasks.

### Agent-owned outcome presentation

Every Agent owns a **user-understandable Markcut presentation** of its own stage outcome, whether the result is a clip, 3D object, image comparison, analysis or plan. Define the presentation objective alongside its input/output and Exit Gate: which real artifacts/scenes demonstrate success, what tradeoffs matter, and what user response (if any) is needed. Use the [DAG Agent Evolution recipe](../recipes/dag-agent-evolution.md) for the workflow. `review.preview` displays a verified Markcut/media outcome; `askquestions` presents targeted Markdown questions as Markcut scenes for clarifications. Use the existing Relay interactive CLI for a managed Task's required human decision. A view-only presentation, question submission, or render receipt is **not** approval. Do not create separate DAG nodes, duplicate Task identity, or demand user action for automatically resolvable decisions. Reusable stage-specific presentation guidance belongs in the owning Project Agent, not as a generic video template imposed on every Project.

### Human interaction within an Agent Task

Set human review requirements in the **project Agent artifact contract**,
not as another `graph.mmd` node or independent Task. Required approval must
suspend the same Agent Task until the owner acts; optional feedback must not
be mistaken for an approval.

For a managed preview, the Agent calls the existing pinned Relay CLI:
`review interactive --path ABS --id JOB --task-id TASK --execution-id EXEC`.
Neo's `review.preview` wrapper renders the chosen media via Markcut, delivers
it to the configured UI/Neo Mobile, and passes the opaque review event through
the existing Events Bus. Relay records `AWAITING_DECISION`, releases the Worker
lease, accepts Approve or Request Changes and requeues the **same Task**.
Request Changes carries feedback to the next execution; a Script Agent may
use its Model executor for semantic editing, then Script verifies the output.
Do not add another DAG/revision Task or turn a delivery receipt into approval.

**Interactive Preview does not create Git commits, tags or snapshots.** The
review decision history belongs to the Relay Task; a verified artifact may
be committed separately with a useful descriptive message when the owning
Agent has a separate versioning requirement. Final Job Review and Git Merge
follow the normal Job policies and are not a consequence of an Agent preview.

## Artifact contract and handoff

Each Agent owns its declared output types. Store reusable schemas in `contracts/<type>.schema.json` (or reference an existing shared schema); define per-run artifact paths under `runs/`. Do not duplicate schema bodies in agent prose.

For structured JSON artifacts:
1. Read the required upstream artifact and its actual version/source evidence.
2. Produce a versioned output with source references/provenance as needed.
3. Explicitly run `agents-relay artifact validate --artifact PATH --schema PATH`.
4. Repair invalid output before handoff. Downstream Agents verify required inputs and consume the current accepted version.
5. Keep prior output versions when later revisions could change dependent work.

The Relay Action checks JSON Schema and reports PASS/FAIL without mutating lifecycle state. **No automatic Plan or Task completion gate is added.** Quality, factual provenance and media/non-JSON checks remain project-specific. A schema-valid artifact is not automatically accepted by a Reviewer.

### Market example: Capture material vs platform delivery

- **Shared Capture material:** The product's established `.market/` is its persistent library. Each Capture delivers an editable Markcut `capture/<id>.md` and the verified source media it needs. A rendered MP4 is not a substitute for the Capture document or its sources.
- **Full Market Run (product DAG):** The Run is a production and publication workflow for the assigned platforms, not a Capture library or just an execution log. Editor assembles the approved story using shared material. Producer delivers and verifies the finished platform-specific videos for the targets named in the Task. Publisher publishes only the approved video revision to the approved destinations/accounts and records verified platform receipts in the Run. Without publication approval, keep the finished videos private and mark publication as pending or on hold; a verified render is not a verified publication.
- **Capture-only Run:** A scoped Capture Run records execution, evidence and temporary QA exports and hands verified editable material back to `.market/`. It does not publish or make platform delivery mandatory.

These are Market's project-level artifact contracts. Do not require every Neo Project to use `.market/` or the same release workflow.

## Revision contract

`graph.mmd` is the normal execution path; the actual Task Tree is expandable historical evidence.

When Final Review returns `CHANGE_REQUIRED`:
1. Reviewer records structured findings against the immutable complete Job result; Reviewer does not edit artifacts.
2. Planner examines findings, Graph dependencies, actual Artifact I/O and versions to identify affected owners and consumers.
3. Create only necessary revision Tasks. Reuse original responsible Agents; never default to an omnipotent revision worker or mechanically rerun every downstream stage.
4. Associate each revision with the original owning Stage Task (normally `parentTaskId`). Record original Task, findings, input/output versions, changed scope and acceptance criteria in durable Task input/result. Do not require unsupported new Task schema fields.
5. Order revisions by actual `dependencies`; revalidate changed outputs and truly invalidated downstream artifacts.
6. Re-review the **complete current Job result**, not merely the modified fragment. Retain previous Tasks, artifacts and reviews unchanged.

Internal Stage Review/Fix via `review run` does not normally create another durable Task. Independent Final Review stays parentless and linked to its Job/version. Relay continues to own all Task lifecycle, recovery and Job completion decisions.

## Project lifecycle contract

Installable/persistent projects expose exactly one optional executable `<project>/neo-project` entrypoint. Neo.app discovers it and calls only commands advertised by its help:

```text
./neo-project setup|start|stop|restart|status|health|uninstall|help
```

- Commands must be idempotent. `setup` prepares dependencies/config without starting work. `start` starts only owned services. `stop` drains/stops. `restart` verifies the replacement.
- `status` emits machine-readable JSON. `health` checks actual dependencies and exits nonzero when unhealthy.
- `uninstall` removes services, never user media, credentials or `runs/`.
- A project or feature may provide a non-empty `setup/bootstrap.md` for interactive installation. Neo.app exposes **Setup with Agent** only when that file exists. `neo project resolve NAME` reports `setup.bootstrap` and `lifecycle.entrypoint` when present; `neo project setup-agent NAME` delegates Chrome launch to the CLI. The button opens a new user Chrome tab at ChatGPT with a short prefilled prompt that names the **absolute bootstrap path** and asks @neo to read it. ChatGPT on its own cannot access the Mac filesystem: the setup agent must use @neo. The user owns the conversation; no Relay Job or Browser Workspace setup session is created.
- The bootstrap coordinates account creation, permissions, ChatGPT Projects/threads, service setup and real first-use verification, with consent gates. It is idempotent, does not contain secrets, and checks existing state before making changes. `./neo-project setup` remains the safe scripted dependency/config preparation step; do not overload it with browser/account setup.
- Pure Agent projects may omit this entrypoint or unsupported commands.
- Reuse PM2/shared Neo service management; never add another scheduler, Task database, MCP server or Neo.app project backend unless a concrete missing capability requires it.
- When a project already has maintained source under `<project>/lib/` and `<project>/scripts/`, **run the owned service directly from `<project>/scripts/`**, importing `<project>/lib/` as needed. Keep the canonical source checkout as runtime authority: do not `npm pack`, install a private `.tgz`, or duplicate source to `runs/.service/{lib,scripts}` just to launch a local PM2 service. Publish versioned packages only for a real external distribution requirement.
- `setup` checks source/runtime dependencies without packaging; `start` is idempotent and must migrate a legacy PM2 package/entrypoint to the canonical script rather than treating the old online process as current. `restart` reloads the current project source and verifies it is healthy; `status` should identify the active entrypoint. Preserve Runs and original media across all lifecycle operations. New code must be reloaded with restart, not assumed hot-updated in a live Node process.

## Creation/refactor workflow and verification

1. Define one repeatable durable outcome and project/shared/Relay ownership.
2. Create the one `graph.mmd` and parse it using the current Relay parser.
3. Update README/AGENTS to reference Graph and describe Task parenting without restating Graph edges.
4. Resolve generic roles against installed Agency Agents/shared profiles; add only discoverable project-specific or missing Agent manifests, declaring useful I/O and reviewer fields.
5. Add structured Artifact Schemas and per-run handoffs, then test valid/invalid examples with the Relay Action.
6. Simulate one cross-stage finding and confirm the Planner can select minimal revision owners/dependencies without a Graph-to-Plan Validator.
7. Add/test the lifecycle script only for persistent services.
8. Execute one real outcome with fresh evidence, QA and any authorized external receipt before claiming production readiness.
9. Reflect reusable lessons in the project's AGENTS, not in a run diary.

A zero exit code, existing file, rendered media, click or attempted publication is not sufficient evidence of success. Respect explicit approval boundaries for publishing, spending and external commitments.

## Contract-first terminal validation

Each project Stage Agent must validate its own declared artifacts against the project's stage contract before reporting `task.completed`. Use the existing `agents-relay artifact validate` for JSON Schemas, plus project-local cross-artifact and media checks when required. A validator must report concrete failures to the **same Worker**, which repairs its own artifacts and reruns validation. Only PASS permits `task.completed`; otherwise publish an accurate `task.failed` event. This is a local self-heal loop, not an extra Relay Task, and must never manufacture evidence or treat a command exit as proof of a rendered media artifact. Project templates may declare URL/path assets for one lightweight preflight; TTS and later-stage artifacts must be produced at the proper DAG stage rather than required in advance. Do not repeat upstream media inference or checksum verification as an Agent acceptance gate.

## Shared TTS audio generation

All Neo Projects share the same callable `neo project tts` capability. The Producer (or any owning Stage) writes final Chinese narration to a text file, then calls `neo project tts --text-file <absolute-text-path> --output <absolute-output>.m4a`. Optional `--voice` and `--rate` select the macOS speech voice and pace; default is Tingting on Neo Master. The command returns verified JSON including `status: PASS`, actual file path, audio duration, and elapsed time. It refuses to overwrite artifacts and fails on missing/invalid media. Never generate TTS at project-run preflight; this belongs after the upstream copy/timing decisions. This first backend is the system's available Chinese voice; it is not a substitute for a validated personal voice clone. New engines and remote-node transports belong behind this shared CLI, not inside individual Project Agents.
