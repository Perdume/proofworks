#!/usr/bin/env bash
# Workspace-wide hygiene rule shared by every crate (CANDIDATES.md §2):
# `cargo tree -e normal -p <crate>` must print the crate itself and nothing else.
# Crate-specific rules (no_std, forbid(unsafe_code), wasm32 build) live in each
# crate's own `make verify`, because SIMD crates isolate unsafe differently.
set -euo pipefail
crate="$1"
tree="$(cargo tree -q -e normal -p "$crate" --prefix none 2>&1)"
lines="$(printf '%s\n' "$tree" | grep -c .)"
if [ "$lines" -ne 1 ]; then
  echo "hygiene: $crate has external normal dependencies:" >&2
  printf '%s\n' "$tree" >&2
  exit 1
fi
echo "hygiene: $crate has 0 external dependencies"
