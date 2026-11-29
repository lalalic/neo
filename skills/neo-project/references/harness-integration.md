# Neo Harness and Independent Project Integration

This is the Neo-side integration contract owned by the [Neo Project Skill](../SKILL.md). For Relay's generic boundary and remaining
Neo-specific runtime references, see
`agents-relay/docs/harness-independence.md` in the Relay source repository.

## Component boundary

- **Neo.app (`neox`)** installs and updates the managed Harness and CLI, hosts
  native macOS permissions and the authenticated MCP gateway, and provides
  user settings. It does not implement Relay workflows.
- **Neo Harness (`neo`)** provides CLI/bootstrap, shared Agents/Skills, direct
  Neo Project discovery and Project-to-Relay execution-context binding.
- **Agents Relay** executes durable Jobs, Tasks and DAGs, performs routing,
  recovery and reviews; Relay is designed to run without Neo.
- **Neo Project** owns its independent Git history, agents, Shortcuts, DAG,
  contracts, code and private Runs.

```text
/Applications/Neo.app               # Native app (if installed)
<app-managed>/harness/              # Managed CLI + shared Agents/Skills
~/Workspace/                        # Default NEO_ROOT
  vlog/.git                         # Independent Project repo
  content-distribution/.git         # Independent Project repo
  other-project/.git
```

The installed Harness path is derived from the actual CLI package location,
**not** from `NEO_ROOT` or a source checkout. Source developers may separately
have `~/Workspace/neo` without making it a required installed path.

## One Neo configuration: `NEO_ROOT`

`NEO_ROOT` is both the name of the logical Projects root and a real,
**optional environment-variable override**. Selection order:

1. `NEO_ROOT` environment variable, when present;
2. `workspace.neoRoot` in `$NEO_HOME/config.toml` (default `~/.neo/config.toml`);
3. Before explicit migration only, `neoRoot` in the legacy
   `~/.config/neo/workspace.json` (or `NEO_WORKSPACE_CONFIG`);
4. `~/Workspace` for a new/default installation.

The shared Rust configuration manager owns the workspace section:

```toml
schemaVersion = 1

[workspace]
neoRoot = "/absolute/path/to/projects-parent"
```

The staged migration is described in [Neo configuration and storage](../../../docs/neo-config.md).
Use `neo config paths` for read-only Neo-owned storage diagnostics.
The native installer owns migration; do not migrate active writers or infer
a Project root from `NEO_HOME`.
Other configuration sections are not yet migrated.

Existing local selections are preserved during migration. Use
`neo workspace show` to inspect the effective directory rather than assuming
a node-specific path. `workspaceRoot` and `projectsRoot` are no longer valid saved
configuration keys. The Neo.app upgrade path converts an existing saved
configuration once, preserving the previously selected project root. A
malformed saved file must not silently trigger a fallback or move files.

Relay's *generic* execution-context `workspaceRoot` is separate from Neo's
saved configuration; when needed Neo supplies the bounded path to Relay as
Job context. Never conflate it with an additional Neo setting.

## Project discovery and source layout

`neo project list`, `neo project resolve <name>` and
`neo project run --project <name>` accept only a direct child directory of
`NEO_ROOT` that has:

- its own Git root (`<project>/.git`), independent of parent Git;
- `AGENTS.md`, `README.md`, and `graph.mmd`;
- additional optional files such as `agents/`, `agents/.shortcut/`,
  `contracts/`, `scripts/` and `project.run.json`.

A local Git repository **does not need a GitHub remote**. Job completion
uses local SQLite and Git; only after `COMPLETED` may Relay optionally
fast-forward-push the verified `main`, without Neo CLI or PR flags. The source
repository's former `neo/vlog` aliases, nested project discovery and
monorepo fallback are intentionally unsupported. Git identity belongs to the
selected Project, not to `lalalic/neo`. A canonical private `runs/` directory
is ignored by Project source Git. Existing media and nested Run Git histories
are never imported, reset, or relocated during source-repo migration.

## Agent, Skill and Shortcut rules

Neo supplies a configured shared root pointing to its installed Harness and
a selected project execution context to Relay. Global, shared, bounded
ancestor and project-local sources are resolved with **closest applicable
project definition taking precedence**. `AGENTS.md` uses bounded folder-up
instruction inheritance; `agents/*.agent.md` uses explicit definition
selection and optional `extends:`. A Shortcut follows its **resolved Agent
source**, not a separate filename search:

```text
project/
  agents/
    director.agent.md
    .shortcut/director.agent.mjs
```

A local Agent without explicit inheritance must not execute an unrelated
same-named workspace Shortcut. `extends: visioner` resolves the named General
Agent from the configured workspace, including in an isolated Job worktree.
An absolute Markdown path is also supported. No additional root is required.

## Escalation and optional Review integration

The Neo deployment configures Relay's external Escalation executor and durable notification transport separately:

```bash
AGENTS_RELAY_ESCALATION_COMMAND='["/opt/homebrew/bin/neo","escalation"]'
AGENTS_RELAY_ESCALATION_NOTIFY_COMMAND='["/opt/homebrew/bin/neo","escalation","notify"]'
```

Relay appends its private handoff, user-action policy and cwd flags. The durable notifier receives a private request file and translates it to the existing NeoY APNs transport. Relay owns managed notification; direct Neo escalation defaults to APNs after a validated needs_user result.
It does not require Neo to be present on other hosts. Neo's Escalation Agent
retains its own recovery and notification policy. An unset/invalid command is
a technical failure, not implicit approval or a human-only decision.

Optional video/Markcut Preview is also **project/provider-owned**. Relay
provides the existing generic `review.interactive.begin/wait/ready/fail/abort`
operations, current execution/revision binding and accepted decision state.
The emitted wait event uses `source.component: interactive-review`; Neo's
Markcut wrapper and native Review Inbox own rendering, notification and human
feedback. Review decisions must be bound to the current Relay Task execution; no Git Commit SHA or preview snapshot is required. A notification or compile receipt alone is never approval.

## Execution and migration safety

The Neo CLI validates Project and Run contracts, then invokes the generic
Relay CLI with the actual Project Git root, graph, required input/contracts,
shared capability location and runtime context. Relay owns lifecycle and
review state. A workflow without publication is valid for a local-only repo.

The historic Neo Master split preserved both source histories and left all
canonical private Runs in place. **Do not automatically rewrite old bound
Relay Jobs**: old `lalalic/neo` Run bindings need a separately verified job
migration, even though new Jobs resolve to the independent repositories.

`neo project run` details remain in
[Neo Project Run Contract](run-contract.md). A project-specific
Agent's Markcut/media validation belongs in the Project or its own Shortcut;
it must not become a required feature of Relay.
