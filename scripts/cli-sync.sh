#!/usr/bin/env bash
# Copy scripts/cli_std.rs (the shared CLI conventions, CLI.md) into every crate
# that ships a binary, as crates/<crate>/src/cli_std.rs. Each crate compiles its
# own copy so it keeps zero dependencies; scripts/cli-conformance.py fails when
# a copy differs from this one.
set -euo pipefail
cd "$(dirname "$0")/.."
n=0
for dir in crates/*/; do
  dir=${dir%/}
  if [ -f "$dir/src/main.rs" ] || [ -d "$dir/src/bin" ]; then
    cp scripts/cli_std.rs "$dir/src/cli_std.rs"
    n=$((n + 1))
  fi
done
echo "cli-sync: copied scripts/cli_std.rs into $n crates"
