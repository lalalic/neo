# Execution performance reports

`neo eval report --job-id ID --format viewer` renders a Job comparison; adding
`--task-id ID` renders the focused Task report. `--mode latest` reads only a
saved report for the exact scope and current template version. The JSON schema
remains `neo.execution-report.v1` for existing compare consumers; the separate
`reportTemplateVersion` field invalidates older saved snapshots for `latest`.

The renderer uses the fixed `eval_report/templates/job.html` and
`eval_report/templates/task.html` layouts. Rust produces escaped table content
from collected JSON; report generation does not call a model or network service.
Keep the two templates static and keep changes to their data contract in the
shared report normalizer.

## Metric definitions

- **Duration:** Task active time is the sum of distinct attempt start-to-terminal
  intervals. Missing start or terminal timestamps make it UNKNOWN. Job elapsed
  time requires authoritative Job execution start and terminal timestamps.
  Relay records `executionStartedAt` at activation and `executionEndedAt` at terminal transition. Older records without either endpoint have null `job.wallClockMs` and N/A in the viewer; Task attempt, Job creation, and Job update times are not substitutes.
- **Tool calls:** one per observed invocation, including calls that failed.
  Category counts classify each call by recorded tool name or recognizable
  command. Native shell calls and static literal commands within Codex code-mode `exec` are recognized; dynamic code is never evaluated. Unrecognized commands remain `execute` or `other`.
- **Reads / files:** a read is a conservative recognized file operand in an
  observed trace call. This is not a filesystem audit. Repeated operands in
  separate calls count repeatedly; unique files use full paths, so equal
  basenames in different directories stay distinct.
- **Searches:** recognized `rg`, `grep`, `git grep`, `find`, `fd`, and
  `ast-grep` command segments, plus tools whose recorded name identifies a
  search operation. Query rows retain safe observed command/query text and
  count repeated segments or tool calls.
- **Tokens:** use the final cumulative Codex token snapshot minus the previous turn baseline for each exact execution-bound turn; sum distinct attempts. Reused threads are sliced by verified turn markers and the unique user assignment binding. Missing baselines, counter resets, or open turns leave token totals unknown. Cached input remains a subset of input; show its
  percentage only when input is known and nonzero. Missing fields or unsupported
  trace coverage produce UNKNOWN rather than a fabricated zero.
- **Coverage:** an observed empty call list is zero. An absent trace is UNKNOWN;
  malformed trace records mark observed call, file, and search aggregates
  partial and token totals UNKNOWN. File coverage is partial when command
  operands could not be classified; search coverage counts recognized search
  commands and search-named tools. Credential-like path or command text is withheld, and a
  withheld path makes the exact distinct-path count UNKNOWN; the viewer shows a lower bound of recognized non-withheld paths. When any trace is missing, known partial counts remain visible with execution coverage.

Trace collection remains local, read-only, and bounded to 256 MiB per trace;
output uses the existing private report directory, HTML escaping, and argument
redaction. Expandable call details show only recorded tool arguments and
available result excerpts. Lifecycle inspection remains available separately
through Relay/JEL.

## Dashboard viewer contract

The private JEL bridge invokes `neo eval report --job-id ID --repo REPO
--mode generate|latest --format viewer`, with `--task-id ID` for a Task view.
It validates the JSON receipt's `jobId`, `repository`, `selection.taskId`, null
`selection.executionId`, and string `html`, then returns `jobId`, `taskId`,
`capturedAt`, `html`, and `cached`. Keep the receipt structured JSON; do not
print raw HTML or change the scoped fields without updating that consumer.
Template version 4 invalidates earlier reports after the per-turn trace and elapsed-time changes.

## Validation evidence

The final Task result records the command results and timings. The fixture
viewer covers the dashboard receipt fields for both Job and Task scopes. A
read-only inspection of historical Relay Job 765 found 11 Tasks and 12
attempts; Job history contained 39 events, all Task lifecycle/progress events
or a merge event, with no Job execution start or terminal event. The actual
Job viewer ran successfully: three Tasks had observed traces and eight had
partial/UNKNOWN traces, so Job trace/token totals remain UNKNOWN. Its elapsed
generation time was bounded by process observation to 55–85 seconds; exact
timing was not retained. Task 2460's actual viewer ran in 1.54 seconds and
matched its 12 observed calls, 142,437 ms attempt duration, and complete token
snapshot. Job wall-clock remains N/A because Relay exposes no Job endpoints.
Historical raw trace contents and paths are not stored in this documentation.
