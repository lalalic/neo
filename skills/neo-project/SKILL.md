---
name: neo-project
description: Create, discover, run, or refactor a Neo Project using its own Git root, canonical Agent Graph, Agent and Artifact contracts, private Runs, quality evals, and optional lifecycle entrypoint. The authoritative Neo Project knowledge lives in this skill and its references.
---

# Neo Project

A Neo Project owns its **domain goal, independent Git repository, Agent Graph, project Agents, Artifact contracts and private Runs**. Neo Harness supplies discovery and shared capabilities; Agents Relay owns durable Job/Task dispatch, Review, Retry and Recovery. Do not duplicate Relay lifecycle or shared Skills inside a Project.

## Choose the workflow and load only its reference

| Intent | Source of truth (in this Skill) |
| --- | --- |
| Create/refactor a project, Graph, Agent, output contract, approval, revision or service lifecycle | [Project contract](references/project-contract.md) |
| Discover projects; choose `NEO_ROOT`; manage shared Workspace configuration with `neo config --help`; inspect Neo-owned storage with `neo config paths`; understand shared/project Agent and Git boundaries | [Harness integration](references/harness-integration.md) |
| Run, resume or request a controlled revision; validate `project.run.json`, select a DAG, manage private Run Git and remote permissions | [Run contract](references/run-contract.md) |
| Audit/author Worker prompts, decision cases or executable Project quality checks | [Worker evals](references/worker-evals.md); load global `skill-builder` for Skill/Agent-eval refactors |
| Design the DAG, Agent Exit Gates, user-facing Markcut presentations, scripts/Shortcuts, JEL and Evals | [DAG → Agent → Script → Shortcut](recipes/dag-agent-evolution.md) |
| Give a Neo capability an owner interface (Neo 小程序: Neo.app native support + site page workshop + WebMCP for user and AI, opened in Design Mode) | [Neo 小程序](references/neo-mini-app.md) |
| Evaluate the Neo Project architecture Skill itself | [Capability eval cases](evals/cases.md) |

## Define a DAG Stage Agent

Author `agents/<name>.agent.md` using the [Agent manifest and runtime handoff](references/project-contract.md#agent-manifest). Put the stage responsibility, the exact domain contracts it must read, its inputs and output ownership, and its Exit Gate in that definition. Bind the stage name in the single `graph.mmd`. Deliver resolved product/Run paths, selected IDs and permissions in the Task assignment, not in reusable role text.

**`AGENTS.md` is for development and maintenance, not DAG runtime.** DAG Stage definitions must not declare or inherit it as project Context; use `contexts: []` only when needed to clear inherited directory Context. This does not change Relay Implementation or Planner's separate development Context. The installed Agents Relay Agent Definition Contract (`contracts/agent-contract.md` in that Skill) owns the frontmatter schema and PromptBuilder behavior; Neo Project owns the domain handoff and Exit Gate.

## Invariants

- One independent Git root per project, directly beneath configured `NEO_ROOT`. Every runnable project has `README.md`, `AGENTS.md`, `graph.mmd`; run-enabled projects additionally declare `project.run.json`.
- `graph.mmd` alone owns the normal Agent DAG; `agents/*.agent.md` owns project-specific roles. Do not copy Graph edges to README, Planner or Agent prose. Use the [Agency Agent Pool](../agency-agents/SKILL.md) for reusable specialist roles through thin local `extends` manifests.
- Each Stage Agent owns declared outputs, validates its own artifacts, and repairs failures before emitting completion. `contracts/*.schema.json` governs structured handoffs, but schema PASS is not human approval or automatic Relay completion.
- Store execution inputs, media, provenance, review history and private state under Git-ignored `runs/`, never in tracked source. Run-producing work stays in the canonical project directory, not a task worktree.
- Run an existing declared DAG directly with `neo project run`: the runner validates the project, Graph, input and project-specific prerequisites and supplies Relay's internal preflight flag. No Spec Kit or independent requirements Preflight Review is needed; stage and publication gates remain unchanged.
- Request a controlled revision only with `neo project rerun`; preserve the same Job, private Run, initial Coordinator and immutable binding. Relay owns revision Tasks, idempotency and dependency-revision workflow.
- Relay owns Job/Task/Review decisions and recovery. Human approval suspends/resumes the **same Task**, and Preview does not create a Git commit or establish approval. Final Review revisions affect only necessary upstream owners and invalidated consumers.
- **Every Agent designs how its outcome is understood by the user**: a meaningful, role-specific Markcut video/scene presentation of results and evidence. Use `review.preview` to show actual artifacts and `askquestions` for questions requiring user judgment. Feedback, viewing and formal approval are different actions; only required approvals block the Exit Gate.
- **Owner interfaces are Neo 小程序:** Neo.app provides native support, a site page on the owner's Neo site provides the workshop, and every page app registers WebMCP tools so the owner and AI use the same page; open it in WebHelm Design Mode. Do not add a native popup for work a page can do. See [Neo 小程序](references/neo-mini-app.md).
- Require explicit authority for publishing, paid generation, uploads or external commitments. Local Git completion and optional post-completion push are separate from publication consent.

## Core Neo Project development loop

1. **DAG first:** define each Agent's responsibility, Tasks, internal workflow and **Exit Gate**, then connect the stages in the single `graph.mmd`.
2. **Script gradually:** automate repeatable work inside an Agent without changing its ownership or bypassing Exit Gate validation.
3. **Shortcut ultimately:** when the entire stage is deterministic and validated end-to-end, replace model execution with an Agent Shortcut while keeping the same DAG node/Agent contract.
4. **JEL feedback:** inspect Relay Job/Task/JEL evidence for retries, Troubleshooter frequency, stage latency, waiting, failed quality gates and DAG bottlenecks; fix causes, not symptoms.
5. **Agent Evals feedback:** convert real failure patterns into targeted decision cases, improve the owning Agent prompt, and re-verify with Evals and subsequent real Runs.
6. **Communicate in Markcut:** each Agent chooses the right scenes, visuals, evidence and questions for its own outcome; use `review.preview` and `askquestions` to engage the user when useful, without inventing approval gates.

Full procedures and safety gates: [DAG → Agent → Script → Shortcut recipe](recipes/dag-agent-evolution.md). Do not introduce a separate prototype-state router or another scheduler.

## Deliver a project change

1. Resolve the canonical independent Project Git root and read that Project's `AGENTS.md`/README, then the relevant reference above. Do not infer Project identity from the Harness checkout or cwd.
2. Identify the requested durable outcome, ownership boundary and minimal affected Agent/Artifact contracts; inspect the actual CLI/parser before assuming syntax.
3. Update the **single** Graph and project-specific manifests/schemas. Reuse shared Skills/Agents; remove obsolete duplicates rather than adding parallel workflows.
4. Verify Graph parsing, manifest resolution/PromptBuilder output, Artifact schema PASS/FAIL, stage Exit Gates and a cross-stage revision/approval decision. Check each Agent can actually communicate its outcome through a playable, relevant Markcut presentation and use questions for meaningful decisions; add real product E2E checks when changes affect user-visible behavior.
5. For a Run change, verify `neo project run --dry-run` first, then check ordinary Relay Job/Task state and delivered artifacts. For a Skill or Agent refactor, add capability-driven evals; do not claim unexecuted model tests passed.
6. Report actual validation evidence and any unverified boundaries. Preserve unrelated repository data and private Runs.

Keep Neo Project policy **here**, not as another canonical file under `docs/`, README, specs or the generic harness bootstrap. Those locations may point to this Skill but must not restate competing project contracts. The global `agents-relay` Skill remains authoritative for Relay internals and lifecycle.
