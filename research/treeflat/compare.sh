#!/usr/bin/env bash
# treeflat against research/treeflat/oracle.py (Python json + ElementTree,
# the spec read independently) and pandas.json_normalize (pinned in
# requirements.txt):
#   1. the oracle re-reads the committed corpus and must print exactly
#      crates/treeflat/tests/data/oracle/python.txt (the quick gate's oracle);
#   2. the oracle and treeflat each write N fresh random answers (new seed)
#      and the oracle N more in no known shape, and both must read all 3N
#      files the same way, in three array modes;
#   3. pandas.json_normalize must give the same columns and cells as the
#      oracle on every JSON answer whose records it flattens by the same
#      rules (objects without arrays).
# Part of `make verify-full` in crates/treeflat. Needs python3 -m venv and pip
# (network on the first run; the venv is kept in target/treeflat-venv).
#
#   research/treeflat/compare.sh [N] [SEED]
set -euo pipefail
ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
R="$ROOT/research/treeflat"
DATA="$ROOT/crates/treeflat/tests/data"
N="${1:-300}"
SEED="${2:-$RANDOM$RANDOM}"
VENV="$ROOT/target/treeflat-venv"
PY="$VENV/bin/python"
if [ ! -x "$PY" ] || ! "$PY" -c 'import pandas' 2>/dev/null; then
  python3 -m venv "$VENV" && "$VENV/bin/pip" install -q --disable-pip-version-check -r "$R/requirements.txt" || {
    echo "treeflat: could not install pandas (no network?); oracle skipped"; exit 0; }
fi
want="$(sed 's/==/ /' "$R/requirements.txt" | tr '\n' ' ')"
have="$("$PY" -c 'import pandas, numpy; print("pandas", pandas.__version__, "numpy", numpy.__version__, end=" ")')"
[ "$want" = "$have" ] || { echo "treeflat: oracle has $have, pinned $want"; exit 1; }

T="$(mktemp -d)"
trap 'rm -rf "$T"' EXIT

# 1. The committed corpus: answers/ then oracle/, files in name order (as tests/oracle.rs reads them).
files=$(cd "$DATA" && ls answers/* oracle/* | grep -v -e '\.opts$' -e '\.expected$' -e '/python\.txt$' |
  awk -F/ '{print $1"\t"$NF"\t"$0}' | LC_ALL=C sort -t"$(printf '\t')" -k1,1 -k2,2 | cut -f3)
(cd "$DATA" && "$PY" -I "$R/oracle.py" dump $files) > "$T/python.txt"
if ! cmp -s "$T/python.txt" "$DATA/oracle/python.txt"; then
  diff "$DATA/oracle/python.txt" "$T/python.txt" | head -20
  echo "treeflat: the oracle reads the committed corpus differently now (oracle drift)"; exit 1
fi
echo "treeflat: the oracle re-read the committed corpus: $(grep -c '^=== ' "$T/python.txt") answers, identical"

# 2. Fresh answers from both generators.
mkdir -p "$T/fresh"
"$PY" -I "$R/oracle.py" gen "$T/fresh" "$N" "$SEED"
(cd "$ROOT" && TREEFLAT_GEN_DIR="$T/fresh" TREEFLAT_GEN_N="$N" TREEFLAT_SEED="$SEED" \
  cargo test -q --release -p treeflat --test oracle env_write_dir -- --nocapture >/dev/null)
"$PY" -I "$R/oracle.py" dump $(LC_ALL=C ls "$T"/fresh/*) > "$T/py-fresh.txt"
(cd "$ROOT" && TREEFLAT_ORACLE_READ="$T/fresh" TREEFLAT_ORACLE_OUT="$T/rs-fresh.txt" \
  cargo test -q --release -p treeflat --test oracle env_read_dir -- --nocapture >/dev/null)
if ! cmp -s "$T/py-fresh.txt" "$T/rs-fresh.txt"; then
  diff "$T/py-fresh.txt" "$T/rs-fresh.txt" | head -20
  echo "treeflat: treeflat and the oracle read fresh answers differently (seed $SEED)"; exit 1
fi
echo "treeflat: $((3 * N)) fresh answers (seed $SEED, $N from each generator, $N in no known shape) read identically: $(grep -c '^row' "$T/rs-fresh.txt") rows in three array modes"

# 3. pandas.json_normalize where its rules are the same.
"$PY" -I "$R/oracle.py" pandas "$DATA"/answers/*.json "$DATA"/oracle/*.json "$T"/fresh/*.json | sed 's/^/treeflat: /'
