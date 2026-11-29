# Neo configuration consolidation (staged migration)

Target: one Neo-owned configuration at `$NEO_HOME/config.toml` (default
`~/.neo/config.toml`), shared by native Harness and macOS Neo.app through the
Rust configuration manager. Relay's own configuration and durable Job/Task
store, Project configuration, credentials, and runtime registries are separate.

## Implemented workspace slice

```toml
schemaVersion = 1

[workspace]
neoRoot = "/absolute/path/to/projects"
```

`neo config --help` lists the commands.
`neo config path`, `neo config validate`, `neo config get workspace.neoRoot`
and `neo config set workspace.neoRoot ABSOLUTE_PATH` operate on this document.
`neo config workspace` emits the typed workspace JSON receipt consumed by
the Swift/Python adapters. Writes hold a stable inter-process lock, preserve
other tables and comments, and replace the file atomically with mode 0600.
The lock wait is bounded to five seconds; configuration reads and writes
reject unsafe file types and documents larger than 1 MiB.
Read-only discovery and help never create config. An invalid canonical document
fails rather than falling back to the old workspace settings.

`neo config migrate` is currently an explicit **workspace-only** migration.
It preserves the old JSON for rollback and does not copy credentials or
other legacy files. Do not activate on a live node until all installed
workspace consumers understand the canonical file; a pre-migration legacy
read is still present for staged compatibility. `NEO_ROOT` remains an effective invocation override; `NEO_WORKSPACE_CONFIG`
selects legacy input only before migration. A missing saved directory can be
repaired with `neo config set workspace.neoRoot ABSOLUTE_PATH`.

## Remaining release gates

- Move the typed deployment, control-plane, project preferences, user feature
  selection, file-mount policy and Neo-owned service settings into the same
  document; separate state and credentials before migration.
- Ensure the app has an independent version-compatible config helper before
  startup, including on fresh installations; avoid dual writes.
- Inventory external direct readers and generated third-party config.
- Verify live reload, backup/rollback, full app build and fresh-install behavior;
  perform a coordinated cutover and retire legacy sources only after E2E checks.
- Verify the three nodes and Relay integration without changing Relay's schema,
  routing policy or SQLite data.

The workspace slice does not authorize a production migration on its own.
