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
  time is the earliest Task attempt start through the latest Task terminal,
  including retry gaps and parallel work; it is never the sum of Task durations.
  Job aggregate duration is N/A; use `job.wallClockMs` for elapsed time.
- **Tool calls:** one per observed invocation, including calls that failed.
  Category counts classify each call by recorded tool name or recognizable
  command. Unrecognized commands remain `execute` or `other`.
- **Reads / files:** a read is a conservative recognized file operand in an
  observed trace call. This is not a filesystem audit. Repeated operands in
  separate calls count repeatedly; unique files use full paths, so equal
  basenames in different directories stay distinct.
- **Searches:** recognized `rg`, `grep`, `git grep`, `find`, `fd`, and
  `ast-grep` command segments, plus tools whose recorded name identifies a
  search operation. Query rows retain safe observed command/query text and
  count repeated segments or tool calls.
- **Tokens:** use the final cumulative Codex token snapshot once per attempt;
  sum distinct attempts. Cached input remains a subset of input; show its
  percentage only when input is known and nonzero. Missing fields or unsupported
  trace coverage produce UNKNOWN rather than a fabricated zero.
- **Coverage:** an observed empty call list is zero. An absent trace is UNKNOWN;
  malformed trace records mark observed call, file, and search aggregates
  partial and token totals UNKNOWN. File coverage is partial when command
  operands could not be classified; search coverage counts recognized search
  commands and search-named tools. Credential-like path or command text is withheld, and a
  withheld path makes the distinct-path count UNKNOWN.

Trace collection remains local, read-only, and bounded to 256 MiB per trace;
output uses the existing private report directory, HTML escaping, and argument
redaction. Expandable call details show only recorded tool arguments and
available result excerpts. Lifecycle inspection remains available separately
through Relay/JEL.
