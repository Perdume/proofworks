#!/usr/bin/env bash
# Copy scripts/cli_std.rs (the shared CLI conventions, CLI.md) into every crate
# whose binaries include it, as crates/<crate>/src/cli_std.rs. Each crate
# compiles its own copy so it keeps zero dependencies; scripts/cli-conformance.py
# fails when a copy differs from this one. A crate with its own CLI layer
# (proofkit) is left alone.
set -euo pipefail
cd "$(dirname "$0")/.."
n=0
for dir in crates/*/; do
  dir=${dir%/}
  [ -d "$dir/src" ] || continue
  if grep -rqs --include='*.rs' --exclude='cli_std.rs' 'cli_std.rs"' "$dir/src"; then
    cp scripts/cli_std.rs "$dir/src/cli_std.rs"
    n=$((n + 1))
  fi
done
echo "cli-sync: copied scripts/cli_std.rs into $n crates"
