# Neo — Your Personal AI OS, on your Mac.

**Mission-first. Project-first. Local-first.**

Connect from anywhere. Run your projects. Pursue your missions.

Neo is a Personal AI OS: an AI operating layer on top of macOS that coordinates agents, projects, workflows, knowledge and tools to pursue your missions and deliver real-world outcomes. It runs on your Mac rather than replacing macOS. Instead of requiring a separate cloud desktop, Neo brings agents to the workspace you already use: your files, browser, applications and connected devices.

## Three principles

| Principle | What it means |
| --- | --- |
| **Mission-first** | Work toward an outcome, not just the next chat response. Review results and recover from failures where possible. |
| **Project-first** | Give each project its own agents, workflows, knowledge and deliverables. Preserve context beyond individual conversations. |
| **Local-first** | Use your Mac as the default execution environment. Connect to cloud models and compute when needed; keep the human in control of permissions and consequential actions. |

Chat is an interface. Agents are the workforce. Projects are the foundation. Mission is the purpose.

## How Neo works

```text
          You + your mission
                  |
             Neo Projects
       context / agents / workflows
                  |
             Agents Relay
      execute / review / recover
                  |
               Your Mac
   browser / files / apps / devices
                  |
          Verified deliverables
```

- [Neo.app and Neo Mobile](https://github.com/lalalic/neox) — native Mac host and iPhone interface.
- [Agents Relay](https://github.com/lalalic/agents-relay) — durable multi-agent jobs, coordination and review.
- [WebHelm](https://webhelm.qili2.com/) — mission-first browser automation in your own Chrome workspace.
- iPhoneHelm — optional iPhone automation (not publicly distributed).
- [Models Gateway](services/models/README.md) and [Neo Compute](skills/neo-compute/SKILL.md) — access to models and on-demand compute.
- [Neo Projects](skills/neo-project/SKILL.md) and reusable [Skills](skills/) — the project and capability layer.

## Get started

Start with the [Neo.app repository](https://github.com/lalalic/neox) for the native host, or explore the [Neo Project Skill](skills/neo-project/SKILL.md) and CLI details below. [Neo homepage](https://neo.qili2.com/).

Neo is also an ongoing AI-character experiment: its [first mission](MISSION.md) is to make $1,000,000 in one year. This is an experimental goal, not a claim of earned revenue or a requirement for other Neo users.

## About this repository

This repository is the public **Neo Harness source**: CLI, bootstrap/discovery tooling, shared agent definitions, and reusable Skills. The native bundle contains the executable and committed Harness assets without requiring a source checkout. Each runnable Neo Project is an independent Git repository directly beneath the configurable `NEO_ROOT` directory.

## Homepage deployment

The public homepage at https://neo.qili2.com/ is served by Cloudflare Workers Static Assets. From the repository root, deploy the `website/` directory with `wrangler deploy --config wrangler.neo-homepage.json`. The **Download Neo for Mac** button uses `/download/mac`, which resolves only the latest published, uploaded GitHub Release DMG (never draft/pre-release) and redirects to the versioned asset. Releases are built and Developer ID signed locally in `neox`, staged as a draft, then notarized and published by the notarize-only action. The existing Pages address is a legacy preview, not the production deployment target. The public hostname serves only website assets and explicitly public bootstrap documents. The independent personal endpoint is https://my.neo.qili2.com/mcp: the `my.neo.qili2.com` DNS CNAME goes directly to the existing `neoy` Cloudflare Tunnel and Neo.app, bypassing the homepage Worker. Do not route the homepage custom domain directly to a tunnel, and do not expose any unauthenticated MCP fallback.

## Native Rust CLI

### Public file shares

Use the installed CLI on the machine running Neo.app; no source checkout or Node.js is needed:

```bash
neo files mount videos /absolute/path/to/shared-videos
neo files list
neo files url /absolute/path/to/shared-videos/demo.mp4
neo files unmount videos
```

Mounts are public and read-only over HTTPS. Mount only deliberately shared directories.
Neo.app reads the same mount configuration on each request; no restart is needed.
An existing mount name must be unmounted before pointing it to a different directory.

The native Rust Harness uses the independently installed Agents Relay CLI (`agents-relay` on PATH) for Prompt Parts and Eval. Neo validates the JSON interface, not a matching binary revision; `NEO_RELAY_EXECUTABLE` is an optional absolute executable override for integration tests or explicit installations. Bootstrap and Eval fail clearly if Relay is absent or incompatible. Build and stage Neo independently with `cargo build --release --locked -p neo-harness-cli --bin neo-rs` followed by `NEO_HARNESS_ROOT="$PWD" target/release/neo-rs package stage /absolute/new/version-directory`. The Neo package does not contain Relay binaries or resources. Rust is the only Harness implementation in this repository. Rollback uses a previous versioned Rust bundle. JavaScript remains only for independent workloads, container internals, Skills and test drivers; it is not a second CLI. Neo.app installer migration from its historical npm distribution is owned by the separate neox repository. See the [live-trial contract](specs/003-neo-harness-rust-port/contracts/cli-live-trial.md).

## Shared Neo configuration

The staged Workspace and unified storage hotfix introduces `$NEO_HOME/config.toml` (default
`~/.neo/config.toml`) and a native manager shared by the Harness and Neo.app.
Use `neo config --help` for the Workspace commands and `neo config paths`
for read-only path diagnostics. Native installation owns the offline storage migration. See [Neo configuration
and storage](docs/neo-config.md) for the flat log directory, migration
requirements and remaining release gates. Other configuration schemas and
independent Agents Relay are unchanged.

## Repository

- `MISSION.md` — canonical Neo identity and mission context for agents and projects.
- `AGENTS.md` — workspace-wide agent operating rules.
- `skills/` — canonical editable Neo skills; the [Neo Project Skill](skills/neo-project/SKILL.md) owns all Neo Project knowledge and links to its detailed reference contracts.
- **Optional iPhoneHelm Skill** — maintained and installed independently from [`lalalic/iphone-helm`](https://github.com/lalalic/iphone-helm). Neo.app's default Harness package does not ship it or the obsolete `neo-use` alias. When explicitly installed under `~/.agents/skills/iphone-helm`, existing Neo skill discovery enables it automatically; see [optional Skills](docs/optional-skills.md).
- `services/models/` — authenticated Models Gateway and Orchestrator Chat; see [Models service](services/models/README.md).
- `skills/mcp-wrapper/` — orchestrate external MCP providers, Relay and the Neo.app Core review service with one-call Markcut Preview wrappers.
- `.bin/` — compatibility and packaging helpers; canonical XChat discovery/resolution scripts live under `skills/xchat-orchestrator/scripts/`.
- `neo agent list [--project PATH]` and `neo agent search QUERY [--project PATH]` — discover context-visible project and shared Agent definitions plus Agency Agents specialist templates; templates require a project manifest before Relay dispatch.
- [Research Agent](agents/research.agent.md) — read-only online and video research: WebHelm acquisition → Markcut Vision with prototype profile (speech-first) → source-linked synthesis and optional project knowledge library.
- `neo token issue --stdout` or `--output`, plus `revoke` — one-hour OAuth PKCE credentials. The old `neo mcp token` spelling remains compatible; see `docs/interactive-mcp-access.md`.
- `neo token login|status|refresh|logout` — explicitly enrolled renewable device credentials. `neo token access --stdout` returns the current access credential only when explicitly requested, refreshing it as needed.
- `neo compute build|run|web|services|doctor|cleanup` — **native Rust** on-demand Docker module: converts a project Dockerfile into a reusable image and runs it through HF Jobs or Vast.ai. Start with the [Neo Compute Skill](skills/neo-compute/SKILL.md) and consult the [Compute service contract](compute/README.md) for details. no separate package is needed. Images and private inputs are never bundled into the Neo CLI.
- `neo computer-use help` and `neo computer-use call COMMAND [--args-file PATH]` — **the only Neo.app MCP tool exposed via local CLI**. Calls are synchronous, bound to a fixed Computer Use subcommand allowlist, and reuse the native app permissions. Other local operations use Shell or WebHelm Skills, not generic MCP passthrough. Local Escalation uses this CLI directly; its workflow is defined in `agents/escalation.agent.md`.
- `neo escalation --handoff-file PATH` — always runs a synchronous on-demand stateless local agent + llama.cpp Metal using Qwen3.5-4B Q4. Uses WebHelm, `neo computer-use`, and Shell; stops model process after the call. A per-host exclusive lock serializes concurrent `neo escalation` requests, including the self-test (default wait 3600s). Change model/inference with `NEO_ESCALATION_MODEL` / `NEO_ESCALATION_ENGINE`. See `docs/local-escalation.md`.
- `neo escalation challenges [--search TEXT] [--limit N]` — inspect original unredacted handoffs, compact attempt outcomes and last-stage crash checkpoints on Neo Master. Stored locally in 0700/0600 directories; do not forward to public logs.
- `neo escalation cases [--search TEXT] [--limit N]` — inspect private deduplicated success/failure/human-handoff experience candidates. See `docs/escalation-experience.md`.
- `skills/xchat-orchestrator/` — self-contained XChat bootstrap, orchestrator protocol, dynamic project discovery, and skill discovery for ChatGPT, Grok, Claude, and other web orchestrators.
- `neo-build-log/` — public build-log production system; each actual episode lives under ignored `runs/`.
- `neo-highlights/` — selective event-to-video project; each highlight execution lives under ignored `runs/`.
- `drama/` — reusable AI drama production engine; series/episode/media executions live under ignored `runs/`.
- `family-tutor/` — public tutoring project surface; real family instances and learner data live under ignored `runs/`.
- `vlog/` and `content-distribution/` — independent local Git repositories on Neo Master (not owned or published by Neo Harness Git). Their media, Run histories, and local state remain under project-owned ignored `runs/`.
- `package.json` — legacy workspace metadata retained during repository-history consolidation.

Nested repositories such as `markcut/`, `neox/`, `wechat-bro/`, and `mac-developer-bridge/` are managed independently and are not committed through this repository.
For Projects enabled for `neo project run`, each project owns a `run-template/.gitignore` and explicit text-artifact allowlist. Run Git is local, nested inside ignored `runs/`, and never pushed. Git safety hooks are checked into `.githooks/`; enable them in the canonical Neo checkout with `git config core.hooksPath .githooks` (or use `npm run push`, which independently checks outgoing Run paths). See [Run Contract](skills/neo-project/references/run-contract.md#local-run-git-versioning).

The [Neo Harness and independent Projects integration](skills/neo-project/references/harness-integration.md)
defines the one-root configuration, Agent/Skill/Shortcut lookup, repository
ownership and the boundary with Agents Relay. It also identifies uncompleted
release gates and historical Job migration work.

## Repository model

Neo Harness owns shared tooling. `neo project list|resolve|run` recognizes only direct children of `NEO_ROOT` whose Git root is **that project**. Legacy source-folders tracked by the Harness Git repository are not runnable Neo Projects. The default `NEO_ROOT` is `~/Workspace`. Before explicit migration the legacy workspace JSON remains the saved source; afterwards `workspace.neoRoot` in the shared TOML is authoritative. `NEO_ROOT` overrides the effective root for an invocation. Migration preserves the selected directory and does not move Projects or Runs.

Every runnable project owns its own `.git`, `AGENTS.md`, `README.md`, `graph.mmd` DAG, and private `runs/`. Each project excludes `runs/` from source Git, while nested Run Git histories remain local and private. No GitHub remote is required. Unmigrated historic project directories may still be present in this source checkout but are not discovered by `neo project`. See [Neo Project Run Contract](skills/neo-project/references/run-contract.md) for execution details.
