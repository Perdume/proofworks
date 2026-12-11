#!/usr/bin/env bash
# icskit against Python's icalendar (pinned in requirements.txt):
#   1. icalendar re-reads the committed corpus and must print exactly
#      crates/icskit/tests/data/oracle/python.tsv (the quick gate's oracle);
#   2. icalendar and icskit each write N fresh random calendars (new seed),
#      and both readers must read all 2N files the same way.
# Part of `make verify-full` in crates/icskit. Needs python3 -m venv and pip
# (network on the first run; the venv is kept in target/icskit-oracle-venv).
#
#   research/icskit/compare.sh [N] [SEED]
set -euo pipefail
ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
R="$ROOT/research/icskit"
DATA="$ROOT/crates/icskit/tests/data"
N="${1:-300}"
SEED="${2:-$RANDOM$RANDOM}"
VENV="$ROOT/target/icskit-oracle-venv"
PY="$VENV/bin/python"
if [ ! -x "$PY" ] || ! "$PY" -c 'import icalendar' 2>/dev/null; then
  python3 -m venv "$VENV" && "$VENV/bin/pip" install -q --disable-pip-version-check -r "$R/requirements.txt" || {
    echo "icskit: could not install icalendar (no network?); oracle skipped"; exit 0; }
fi
want="$(sed 's/==/ /' "$R/requirements.txt")"
have="icalendar $("$PY" -c 'import icalendar; print(icalendar.__version__)')"
[ "$want" = "$have" ] || { echo "icskit: oracle is $have, pinned $want"; exit 1; }

T="$(mktemp -d)"
trap 'rm -rf "$T"' EXIT

# 1. The committed corpus, files in name order (as tests/oracle.rs reads them).
files=$( (cd "$DATA" && ls export/*.ics oracle/*.ics) | awk -F/ '{print $NF"\t"$0}' | LC_ALL=C sort | cut -f2)
(cd "$DATA" && "$PY" -I "$R/oracle.py" read $files) > "$T/python.tsv"
if ! cmp -s "$T/python.tsv" "$DATA/oracle/python.tsv"; then
  diff "$DATA/oracle/python.tsv" "$T/python.tsv" | head -20
  echo "icskit: icalendar reads the committed corpus differently now (oracle drift)"; exit 1
fi
echo "icskit: $have re-read the committed corpus: $(wc -l < "$T/python.tsv") events, identical"

# 2. Fresh calendars from both writers.
mkdir -p "$T/fresh"
"$PY" -I "$R/oracle.py" write "$T/fresh" "$N" "$SEED"
(cd "$ROOT" && ICSKIT_GEN_DIR="$T/fresh" ICSKIT_GEN_N="$N" ICSKIT_SEED="$SEED" \
  cargo test -q --release -p icskit --test oracle env_write_dir -- --nocapture >/dev/null)
"$PY" -I "$R/oracle.py" read $(LC_ALL=C ls "$T"/fresh/*.ics) | sed "s|^$T/fresh/||" > "$T/py-fresh.tsv"
(cd "$ROOT" && ICSKIT_ORACLE_READ="$T/fresh" ICSKIT_ORACLE_OUT="$T/rs-fresh.tsv" \
  cargo test -q --release -p icskit --test oracle env_read_dir -- --nocapture >/dev/null)
if ! cmp -s "$T/py-fresh.tsv" "$T/rs-fresh.tsv"; then
  diff "$T/py-fresh.tsv" "$T/rs-fresh.tsv" | head -20
  echo "icskit: icskit and icalendar read fresh calendars differently (seed $SEED)"; exit 1
fi
echo "icskit: $((2 * N)) fresh calendars (seed $SEED, $N from each writer), $(wc -l < "$T/rs-fresh.tsv") events read identically"
