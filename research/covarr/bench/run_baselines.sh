#!/usr/bin/env bash
# Re-runs every baseline on instances.tsv into results/{rust,py}_baselines.tsv.
# Rust baselines run one (instance, tool) per process: pict-engine 0.1.0 aborts
# (panic inside its extern "C" API) on some constrained models, recorded as `abort`.
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
cargo build -q --release --manifest-path "$here/harness/Cargo.toml"
h="$here/harness/target/release/covarr-bench-harness"
out="$here/results/rust_baselines.tsv"
mkdir -p "$here/results"
printf 'id\ttool\trows\tvalid\tseconds\n' > "$out"
tmp="$(mktemp)"
grep -v '^#' "$here/instances.tsv" | while IFS= read -r line; do
  [ -z "$line" ] && continue
  printf '%s\n' "$line" > "$tmp"
  id="${line%%$'\t'*}"
  for tool in pict-engine lattice-engine; do
    r="$("$h" "$tmp" "$tool" 2>/dev/null | tail -n +2 || true)"
    [ -z "$r" ] && r="$(printf '%s\t%s\t-\tabort\t-' "$id" "$tool")"
    printf '%s\n' "$r" | tee -a "$out"
  done
done
python3 "$here/py_baselines.py" "$here/instances.tsv" 900 > "$here/results/py_baselines.tsv"
