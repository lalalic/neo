# Neo configuration and storage consolidation (staged migration)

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

## MCP OAuth callbacks

The native OAuth gateway owns matching, PKCE and migration. Rust owns the
shared TOML lock, atomic writes, and the shipped default catalog
(`crates/neo-cli/src/oauth-callback-defaults.toml`, embedded in the CLI).
Only user differences belong in `config.toml`:

```toml
[mcp.oauth]
disabled_callbacks = ["chatgpt-connector"]

[[mcp.oauth.callback_overrides]]
id = "my-custom-client"
url = "https://example.org/oauth/callback"
consent_origin = true
```

An override with the same ID replaces a shipped rule; disabled IDs suppress
shipped rules after upgrades. Missing lists mean no user differences.
The gateway migrates the previous full `callbacks` array, retaining modified
and custom rules and recording missing default IDs as disabled, including an
explicitly empty legacy policy. Invalid or conflicting policy fails closed.
`neo config oauth-callbacks policy` reads defaults and raw user state;
`policy-replace ABSOLUTE_CHANGE_JSON` compare-and-sets that snapshot.
Unrelated TOML sections and comments survive. Use authenticated setup commands
for effective policy. Older incompatible readers require restoring the saved
pre-migration configuration on rollback.

## Unified storage layout

The native `neo-paths` crate owns the CLI and Models Gateway storage
resolver. Neo.app's startup-time Swift resolver and its native Core and
installer adapters implement the same layout marker and `NEO_HOME` contract.
The app does not require a running Harness to determine its paths.

```text
$NEO_HOME/                   # default ~/.neo
  config.toml
  layout-v1                  # atomic migration completion marker
  data/
    app/                     # former NeoY Application Support, intact
    harness/                 # former ~/.local/share/neo, intact
    service-config/          # remaining Neo-owned service files, intact
  state/
    harness/
    app-handoff/
    execution-queue/
    package-service-updater/
  versions/harness/          # existing versioned bundle and activation record
  cache/
  logs/                      # flat; no subdirectories
    tool-calls.jsonl
    tool-calls-<timestamp>-<uuid>.jsonl
    tunnel.log
    launchd.out.log
    launchd.err.log
    ...
```

Operational logs, archived audit files, historical nested log trees and the
known Neo-owned Models, Compute and Shortcuts service log files are flattened
into `logs/` with distinct names. Job-specific stdout/stderr and traces that
are part of a durable job or private record keep their original artifact
hierarchy under the migrated data/state roots. They are not global logs.
macOS system-managed logging, LaunchAgent definitions, TCC, Keychain,
Relay, independent Projects and third-party stores remain outside this layout.
The existing version package layout is preserved inside `versions/harness`;
the legacy absolute launcher paths remain valid through directory aliases.

### Installer-owned offline migration

```sh
neo config --help
neo config paths
```

`neo config paths` is read-only, including interrupted migration diagnostics.
There is no standalone public storage migration command. The native Neo.app
installer checks the matching installed Harness, runs internal preflight,
imports Workspace configuration, and performs the one-time migration before
installing the signed app. On a fresh host the matching native Harness must
be provisioned first.

The first cutover requires offline maintenance with ALL affected writers and
their supervisors stopped, including background Core jobs, package
publishers and model/compute services. The installer checks known launchd
jobs and Core/App processes and refuses migration when open files are
detected. It does not kill arbitrary jobs or guarantee that external
writers cannot restart. Run the installer outside the App/Core process
tree, with a verified backup. A pending migration is resumed by rerunning
the native installer, not a separate CLI. The first-cutover watchdog retains
the pre-layout app backup and will not automatically launch an incompatible
older binary. It records successful app readiness only after the health gate.

The migrator uses same-filesystem renames, refuses pre-existing destination
collisions or unsafe log entries, records an owner-private plan and cursor in
`state/layout-migration*`, and verifies the moved objects before publishing the
layout marker. An interrupted migration can be resumed through the native installer;
the new native consumers reject an unfinished migration instead of writing
to legacy roots. Legacy directory aliases and selected log-file aliases
preserve absolute references, not duplicate copies. Nested archived log
filenames are recorded in the plan; some historical paths change. The
migration does not automatically reverse completed moves. Back up and verify
recovery before production cutover. An old App rollback is not a supported
configuration rollback by itself: it could write legacy Workspace JSON or
recreate historical log subdirectories.

Before cutover, path resolution remains compatible with the old layout.
After cutover, all updated consumers use the new root; independent legacy
consumers must be upgraded before retained aliases are retired. Markcut and the MCP wrapper use `$NEO_HOME/data/app` directly, including deployments with no legacy alias. Remaining module
settings are still JSON/YAML where owned by their existing service, not
silently combined into the Workspace TOML.

## Remaining release gates

- Move the typed deployment, control-plane, project preferences, user feature
  selection, file-mount policy and Neo-owned service settings into the same
  document; separate state and credentials before migration.
- Verify the app has an independent version-compatible config helper before
  startup, including on fresh installations; avoid dual writes.
- Verify external direct readers, generated third-party config, launchd/PM2
  log consumers and absolute-path activation receipts during live cutover.
- Verify live reload, backup/rollback, full app build and fresh-install behavior;
  perform a coordinated cutover and retire legacy sources only after E2E checks.
- Verify the three nodes and Relay integration without changing Relay's schema,
  routing policy or SQLite data.

The staged Workspace and path slices do not authorize a production migration on their own.
