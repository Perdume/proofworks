#!/usr/bin/env bash
# Fresh k8s_quantity check: new quantities and pairs from a seed never checked
# in, labelled live by the pinned apimachinery v0.37.3 oracle, then replayed
# through the devfacts tool by the same checker as the recorded corpus.
#
#   research/devfacts/schedule/live-k8s.sh [SEED] [N]
#
# Needs Go (and network on the first oracle build). Exit 0 = all equal.
set -euo pipefail
ROOT="$(cd "$(dirname "$0")/../../.." && pwd)"
SEED="${1:-$(date +%s)}"
N="${2:-20000}"
TMP="$(mktemp -d /tmp/devfacts-k8s.XXXXXX)"
trap 'rm -rf "$TMP"' EXIT
R="$ROOT/research/k8squantity"
[ -x "$R/oracle/bin/oracle" ] || "$R/oracle/build.sh"
python3 -I "$R/gen_corpus.py" --fresh "$SEED" "$N" "$TMP/fresh.txt"
"$R/oracle/bin/oracle" parse < "$TMP/fresh.txt" > "$TMP/fresh.tsv"
"$R/oracle/bin/oracle" pairs < "$TMP/fresh.txt.pairs" > "$TMP/fresh-pairs.tsv"
cd "$ROOT"
DEVFACTS_K8SQ_FRESH="$TMP" cargo test -q --release -p devfacts --test schedule \
  k8s_quantity_matches_fresh_apimachinery_labels -- --nocapture 2>&1 \
  | tee "$TMP/log" | grep -E 'oracle:|panicked|FAILED' || true
grep -q 'test result: ok. 1 passed' "$TMP/log" || { echo "live-k8s: FAILED (seed $SEED)"; exit 1; }
echo "live-k8s: seed $SEED all equal"
