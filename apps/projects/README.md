# Neo 项目

One page for every Neo Project under `NEO_ROOT`, at `https://my.neo.qili2.com/projects/`
(the manifest's `was` makes Neo.app redirect that address to `/apps/projects/`; Neo.app is unchanged).

- **Collected, never listed:** each request reads the direct children of `NEO_ROOT` (the variable,
  then `workspace.neoRoot` in `$NEO_HOME/config.toml`, then the legacy file, then `~/Workspace`) by the
  Neo Project discovery rule: own `.git`, `README.md`, `AGENTS.md`, `graph.mmd`. Git folders missing
  any of these are shown apart, with what they lack. Same set as `neo project list`.
- **Create:** folder, README, AGENTS.md, `graph.mmd` bound to a first agent, `agents/<agent>.agent.md`,
  `.gitignore` for `runs/`, `git init -b main` and one commit.
- **Delete:** the whole folder, private `runs/` and Git history included, is moved to `~/.Trash`; the
  name must be typed back.
- **Edit:** README and `agents/*.agent.md` are edited as text on the page; DAG files are edited
  through the WebMCP DAG tools below (the page shows them on the Workflow tab). Each save carries the version
  the page read, so a stale page never overwrites another edit, and is committed in that project's own
  Git, limited to the files it touched. Writes run one at a time; reads use `--no-optional-locks`.
- **DAGs:** `graph.mmd` is always there and is the fallback. Named DAGs live in `project.run.json`
  (`graphs`, `defaultDag`); add, register, remove and make default need that file. `server/graph.mjs`
  checks the Mermaid text (header, cycles, agent-bound nodes, agents not in `agents/`) and the page
  draws it. Errors block a save; warnings do not. A DAG used by a `sources` entry cannot be removed.
- An agent still used in a DAG cannot be deleted.
- **Workflow:** the first tab (there is no separate DAG tab) draws the chosen DAG (the picker names
  each DAG by its first comment when that starts `%% Name:`, e.g. `%% 开通: …`), at first as the DAG alone;
  “展开 agent 流程图” draws each agent's own flowchart (the `## Flow` mermaid block in its agent.md)
  inside its node, and “只看 DAG” goes back, using `web/owner/project-chart.js`. A flowchart is
  optional: an agent without one is one box with its description; a click on a stage opens its agent, where the agent's chart redraws as you type.
  Node types (`action:`, `script:`, `model:`, `skill:`, `gate:`, `guard:`, `choice:`) follow the
  neo-project chart contract. `project-chart.js` and `.css` are byte-identical copies of the Agents
  Relay dashboard's, so the Relay console draws a Job the same way; change both together.
- WebMCP tools: `projects_list`, `_get`, `_create`, `_delete`, `_readme_save`, `_agent_save`,
  `_agent_delete`, `_dag_check`, `_chart_get`, `_agent_chart_check`, `_dag_save`, `_dag_add`, `_dag_remove`, `_dag_default`. A tool never
  changes the page address (Chrome would drop its answer); it shows its result in place.

Test: `node --test apps/projects/test/*.test.mjs`
