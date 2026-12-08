#!/usr/bin/env bash
# Re-runs covarr on every benchmark instance (60 s wall clock, 1 thread each,
# 4 instances in parallel) and rewrites the certificates in
# crates/covarr/catalog/bench (unconstrained) and crates/covarr/bench/constrained
# (models with forbidden combinations), then the merged table
# crates/covarr/bench/results.tsv. Baseline tables are not re-run here:
#   harness:   cargo run --release --manifest-path research/covarr/bench/harness/Cargo.toml -- research/covarr/bench/instances.tsv
#   python:    python3 research/covarr/bench/py_baselines.py research/covarr/bench/instances.tsv
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
root="$(cd "$here/../../.." && pwd)"
crate="$root/crates/covarr"
bin="$root/target/release/covarr"
secs="${COVARR_BENCH_SECONDS:-60}"
jobs="${COVARR_BENCH_JOBS:-4}"
(cd "$root" && cargo build -q --release -p covarr)
mkdir -p "$crate/catalog/bench" "$crate/bench/constrained"
python3 "$here/make_models.py" "$here/instances.tsv" "$crate/bench/constrained"
run_one() {
  id="$1"; t="$2"; levels="$3"; forb="$4"
  if [ "$forb" = "-" ]; then
    "$bin" ca "$t" --levels "$levels" --time "$secs" --seed 1 --quiet -o "$crate/catalog/bench/$id.ca"
  else
    "$bin" gen "$crate/bench/constrained/$id.model" -t "$t" --time "$secs" --seed 1 --quiet -o "$crate/bench/constrained/$id.tsv"
  fi
  echo "done $id"
}
export -f run_one; export bin crate secs
python3 "$here/make_models.py" --list "$here/instances.tsv" | xargs -P "$jobs" -L 1 bash -c 'run_one "$@"' _
python3 "$here/merge.py" "$here" "$crate"
