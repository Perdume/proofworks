#!/usr/bin/env bash
# git color values (`color.*`, `git config --type=color`) against the
# gitconfig CLI and against gix-config-value 0.21.2 (gix-config 0.63.0).
#
# Needs git (2.43 here: the CLI runs with --git244, no #rgb), cargo with
# crates.io (or a warm cache), python3. Builds under $W, outside the
# workspace (the zero-dependency rule keeps the harness as .txt here).
#
# Usage: ./run.sh > LOG.txt 2>&1
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
repo="$(cd "$here/../../.." && pwd)"
W="${W:-/tmp/gitconfig-color}"
mkdir -p "$W/src"
(cd "$repo" && cargo build -q --release -p gitconfig --bin gitconfig)
echo "== gitconfig get/get-urlmatch --type color vs $(git --version)"
python3 "$here/cli_diff.py" "$repo/target/release/gitconfig" 6000 5eed0c01
sed "s|@REPO@|$repo|g" "$here/Cargo.toml.txt" > "$W/Cargo.toml"
cp "$here/gix-color.rs.txt" "$W/src/main.rs"
(cd "$W" && cargo build -q --release 2>&1 | grep -E '^(error|warning)' -A5 || true)
echo "== gix-config-value 0.21.2 Color vs gitconfig::color::parse (git 2.46+)"
python3 "$here/gix_diff.py" "$W/target/release/gixcolor"
