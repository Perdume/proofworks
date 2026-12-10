#!/usr/bin/env bash
# Workspace-wide hygiene rule shared by every crate (candidates/CANDIDATES.md §2):
# `cargo tree -e normal -p <crate>` must print the crate itself and nothing else.
# Crate-specific rules (no_std, forbid(unsafe_code), wasm32 build) live in each
# crate's own `make verify`, because SIMD crates isolate unsafe differently.
#
# A bundle is the one exception. A crate whose Cargo.toml says
#     [package.metadata.proofworks]
#     bundle = true
# exists to ship several crates of this workspace as one product, so it may
# depend on them, and still on nothing from outside: every line of its
# dependency tree must be a path inside this repository.
set -euo pipefail
crate="$1"
root="$(cd "$(dirname "$0")/.." && pwd)"
# cargo prints the paths of path dependencies the way the OS spells them. On
# Windows (Git Bash) that is C:\...\crates\x while $root is /c/.../, so compare
# both with forward slashes and the drive spelled as cargo spells it.
root_cargo="$root"
if command -v cygpath >/dev/null 2>&1; then root_cargo="$(cygpath -m "$root")"; fi
tree="$(cargo tree -q -e normal -p "$crate" --prefix none 2>&1 | tr '\\' '/')"
if grep -A4 -F '[package.metadata.proofworks]' "$root/crates/$crate/Cargo.toml" 2>/dev/null | grep -qE '^[[:space:]]*bundle[[:space:]]*=[[:space:]]*true[[:space:]]*$'; then
  outside="$(printf '%s\n' "$tree" | grep . | grep -vF "($root_cargo/crates/" || true)"
  if [ -n "$outside" ]; then
    echo "hygiene: bundle $crate depends on code outside this workspace:" >&2
    printf '%s\n' "$outside" >&2
    exit 1
  fi
  count="$(printf '%s\n' "$tree" | grep . | sed 's/ (\*)$//' | sort -u | grep -c .)"
  echo "hygiene: bundle $crate has 0 external dependencies ($((count - 1)) workspace crates)"
  exit 0
fi
lines="$(printf '%s\n' "$tree" | grep -c .)"
if [ "$lines" -ne 1 ]; then
  echo "hygiene: $crate has external normal dependencies:" >&2
  printf '%s\n' "$tree" >&2
  exit 1
fi
echo "hygiene: $crate has 0 external dependencies"
