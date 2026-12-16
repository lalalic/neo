# Native CLI acceptance drivers

Run from the Neo repository root after building the indicated native binary. These are manual black-box acceptance tools, not part of the routine `npm run test:js` suite. They use real subprocesses and, for explicit live options, may read the installed Neo.app or Relay; do not enable live options without authorization. No GPU rental is required.

- `verify-rust-harness-cli-blackbox.mjs --isolated-only`: isolated read-only CLI contract.
- `verify-rust-harness-cli-write-blackbox.mjs`: controlled writes into disposable fixtures, including isolated Relay.
- `verify-rust-harness-interaction-blackbox.mjs`: synthetic local interaction; `--live-ui` is opt-in.
- `verify-rust-harness-oauth-blackbox.mjs`: loopback TLS/OAuth fixture.
- `verify-rust-harness-readonly.mjs`: actual installed-machine read-only probes.
- `verify-rust-harness-release-blackbox.mjs`: preview release installation and rollback in a temporary prefix.
- `verify-rust-harness-reliability-blackbox.mjs`: release binary fault injection.
- `verify-rust-relay-isolated.mjs /absolute/agents-relay/repo`: disposable Relay integration, with optional terminal/reliability modes.

For example: `node crates/neo-cli/tests/acceptance/verify-rust-harness-cli-blackbox.mjs --isolated-only`. The migration acceptance contracts in `crates/neo-cli/docs/contracts/` document prerequisites and historical evidence.

The original Rust-port Spec Kit snapshot is available in Git history. Use these current owner-local test drivers and the referenced contracts for release checks; retained acceptance evidence is dated, not proof of the current build. Isolated write-path E2E and real Docker/provider/relay live acceptance remain separate gates when relevant. No paid provider run without explicit authorization.
