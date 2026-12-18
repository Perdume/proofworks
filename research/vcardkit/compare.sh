#!/usr/bin/env bash
# vcardkit against Python's vobject (pinned in requirements.txt):
#   1. vobject re-reads the committed corpus and must print exactly
#      crates/vcardkit/tests/data/oracle/python.tsv (the quick gate's oracle);
#   2. Python and vcardkit each write N fresh random files (new seed), and
#      both readers must read all 2N files the same way.
# Part of `make verify-full` in crates/vcardkit. Needs python3 -m venv and pip
# (network on the first run; the venv is kept in target/vcardkit-venv).
#
#   research/vcardkit/compare.sh [N] [SEED]
set -euo pipefail
ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
R="$ROOT/research/vcardkit"
DATA="$ROOT/crates/vcardkit/tests/data"
N="${1:-300}"
SEED="${2:-$RANDOM$RANDOM}"
VENV="$ROOT/target/vcardkit-venv"
PY="$VENV/bin/python"
if [ ! -x "$PY" ] || ! "$PY" -c 'import vobject' 2>/dev/null; then
  python3 -m venv "$VENV" && "$VENV/bin/pip" install -q --disable-pip-version-check -r "$R/requirements.txt" || {
    echo "vcardkit: could not install vobject (no network?); oracle skipped"; exit 0; }
fi
want="$(sed 's/==/ /' "$R/requirements.txt")"
have="vobject $("$PY" -c 'import importlib.metadata as m; print(m.version("vobject"))')"
[ "$want" = "$have" ] || { echo "vcardkit: oracle is $have, pinned $want"; exit 1; }

T="$(mktemp -d)"
trap 'rm -rf "$T"' EXIT

# 1. The committed corpus, files in name order (as tests/oracle.rs reads them).
files=$( (cd "$DATA" && ls export/*.vcf oracle/*.vcf) | awk -F/ '{print $NF"\t"$0}' | LC_ALL=C sort | cut -f2)
(cd "$DATA" && "$PY" -I "$R/oracle.py" read $files) > "$T/python.tsv"
if ! cmp -s "$T/python.tsv" "$DATA/oracle/python.tsv"; then
  diff "$DATA/oracle/python.tsv" "$T/python.tsv" | head -20
  echo "vcardkit: vobject reads the committed corpus differently now (oracle drift)"; exit 1
fi
echo "vcardkit: $have re-read the committed corpus: $(wc -l < "$T/python.tsv") contacts, identical"

# 2. Fresh files from both writers.
mkdir -p "$T/fresh"
"$PY" -I "$R/oracle.py" write "$T/fresh" "$N" "$SEED"
(cd "$ROOT" && VCARDKIT_GEN_DIR="$T/fresh" VCARDKIT_GEN_N="$N" VCARDKIT_SEED="$SEED" \
  cargo test -q --release -p vcardkit --test oracle env_write_dir -- --nocapture >/dev/null)
"$PY" -I "$R/oracle.py" read $(LC_ALL=C ls "$T"/fresh/*.vcf) > "$T/py-fresh.tsv"
(cd "$ROOT" && VCARDKIT_ORACLE_READ="$T/fresh" VCARDKIT_ORACLE_OUT="$T/rs-fresh.tsv" \
  cargo test -q --release -p vcardkit --test oracle env_read_dir -- --nocapture >/dev/null)
if ! cmp -s "$T/py-fresh.tsv" "$T/rs-fresh.tsv"; then
  diff "$T/py-fresh.tsv" "$T/rs-fresh.tsv" | head -20
  echo "vcardkit: vcardkit and vobject read fresh files differently (seed $SEED)"; exit 1
fi
v() { awk -F'\t' -v v="$1" '$2 == v' "$T/rs-fresh.tsv" | wc -l; }
echo "vcardkit: $((2 * N)) fresh files (seed $SEED, $N from each writer), $(wc -l < "$T/rs-fresh.tsv") contacts (vCard 2.1: $(v 2.1), 3.0: $(v 3.0), 4.0: $(v 4.0)) read identically"
