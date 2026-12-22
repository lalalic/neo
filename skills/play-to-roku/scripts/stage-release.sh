#!/bin/bash
# Build into a new output directory; never operate the live TV or server.
set -euo pipefail
root=$(cd "$(dirname "$0")/.." && pwd)
[[ $# == 1 && "$1" = /* && ! -e "$1" ]] || { echo 'Usage: stage-release.sh /absolute/new/output'; exit 2; }
out="$1"
mkdir -p "$out"
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$out/target}"
cargo test --locked --manifest-path "$root/rust/Cargo.toml"
cargo build --release --locked --manifest-path "$root/rust/Cargo.toml"
cp "$CARGO_TARGET_DIR/release/neo-roku-service" "$out/neo-roku-service"
(cd "$root/channel" && zip -q -r "$out/iyf-roku.zip" manifest source components images fonts)
unzip -tq "$out/iyf-roku.zip"
