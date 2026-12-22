#!/bin/bash
set -euo pipefail
root=$(cd "$(dirname "$0")/.." && pwd)
[[ $# == 1 && -f "$1/neo-roku-service" && -f "$1/iyf-roku.zip" && -f "$1/live-tv.json" ]] || { echo 'Usage: install-staged.sh /path/to/verified-stage'; exit 2; }
stage="$1"
version=$(sed -n 's/^version = "\([0-9.]*\)"$/\1/p' "$root/rust/Cargo.toml" | head -1)
[[ -n "$version" ]] || exit 2
out="$HOME/.local/lib/neo-roku-service/$version"
config="$HOME/Library/Application Support/NeoRoku/live-tv.json"
[[ ! -e "$out" ]] || { echo "Version already installed; refusing overwrite"; exit 2; }
umask 077
mkdir -p "$(dirname "$config")" "$(dirname "$out")"
if [[ ! -e "$config" ]]; then install -m 600 "$stage/live-tv.json" "$config"; fi
mkdir "$out"
install -m 755 "$stage/neo-roku-service" "$out/neo-roku-service"
install -m 644 "$stage/iyf-roku.zip" "$out/iyf-roku.zip"
echo "Installed candidate: $out (not activated)"
