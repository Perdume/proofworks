#!/usr/bin/env bash
# pwko against its oracles:
#   1. the English word lists and keyboard graphs are exactly what zxcvbn's
#      own data gives (extract_lists.py --check; the pinned raw lists are
#      downloaded once into target/pwko-zxcvbn-data);
#   2. zxcvbn (pinned in requirements.txt) re-scores the committed corpus and
#      must print exactly crates/pwko/tests/data/oracle/zxcvbn.tsv;
#   3. zxcvbn scores N fresh passwords (new seed) and pwko's zxcvbn profile
#      must agree on every one (tests/oracle.rs; equal-cost ties counted);
#   4. the independent Python 2-beolsik decoder re-makes both committed
#      recordings and decodes N fresh key strings exactly as pwko does.
# Part of `make verify-full` in crates/pwko. Needs python3 -m venv and pip
# (network on the first run; the venv is kept in target/pwko-venv).
#
#   research/pwko/compare.sh [N] [SEED]
set -euo pipefail
ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
R="$ROOT/research/pwko"
DATA="$ROOT/crates/pwko/tests/data/oracle"
N="${1:-20000}"
SEED="${2:-$RANDOM$RANDOM}"
VENV="$ROOT/target/pwko-venv"
PY="$VENV/bin/python"
if [ ! -x "$PY" ] || ! "$PY" -c 'import zxcvbn' 2>/dev/null; then
  python3 -m venv "$VENV" && "$VENV/bin/pip" install -q --disable-pip-version-check -r "$R/requirements.txt" || {
    echo "pwko: could not install zxcvbn (no network?); oracle skipped"; exit 0; }
fi
want="$(sed 's/==/ /' "$R/requirements.txt")"
have="zxcvbn $("$PY" -c 'import importlib.metadata as m; print(m.version("zxcvbn"))')"
[ "$want" = "$have" ] || { echo "pwko: oracle is $have, pinned $want"; exit 1; }

T="$(mktemp -d)"
trap 'rm -rf "$T"' EXIT

# 1. The word lists and keyboard graphs.
rc=0
"$PY" -I "$R/extract_lists.py" --check || rc=$?
if [ "$rc" -eq 3 ]; then
  echo "pwko: zxcvbn's raw lists could not be downloaded; data check skipped"
elif [ "$rc" -ne 0 ]; then
  exit 1
fi

# 2. The committed corpus.
"$PY" -I "$R/oracle.py" corpus > "$T/corpus.hex"
"$PY" -I "$R/oracle.py" score "$T/corpus.hex" > "$T/zxcvbn.tsv"
if ! cmp -s "$T/zxcvbn.tsv" "$DATA/zxcvbn.tsv"; then
  diff "$DATA/zxcvbn.tsv" "$T/zxcvbn.tsv" | head -20
  echo "pwko: zxcvbn scores the committed corpus differently now (oracle drift)"; exit 1
fi
echo "pwko: $have re-scored the committed corpus: $(wc -l < "$T/zxcvbn.tsv") passwords, identical"

# 3. Fresh passwords.
"$PY" -I "$R/oracle.py" gen "$N" "$SEED" > "$T/fresh.hex"
"$PY" -I "$R/oracle.py" score "$T/fresh.hex" > "$T/fresh.tsv"
if ! (cd "$ROOT" && PWKO_ZXCVBN_CHECK="$T/fresh.tsv" \
    cargo test -q --release -p pwko --test oracle env_zxcvbn_check -- --nocapture) > "$T/fresh.log" 2>&1; then
  grep -E -A1 'MISMATCH' "$T/fresh.log" | head -20 || tail -20 "$T/fresh.log"
  echo "pwko: pwko and zxcvbn differ on fresh passwords (seed $SEED)"; exit 1
fi
grep -o 'oracle: zxcvbn.*' "$T/fresh.log" | sed "s/^oracle: /pwko: /; s/\$/ (seed $SEED)/"

# 4. 2-beolsik.
"$PY" -I "$R/beolsik.py" syllables > "$T/syllables.tsv"
"$PY" -I "$R/beolsik.py" random 3000 20261211 > "$T/random.tsv"
for f in syllables random; do
  if ! cmp -s "$T/$f.tsv" "$DATA/beolsik-$f.tsv"; then
    diff "$DATA/beolsik-$f.tsv" "$T/$f.tsv" | head -20
    echo "pwko: the Python decoder makes beolsik-$f.tsv differently now (oracle drift)"; exit 1
  fi
done
"$PY" -I "$R/beolsik.py" random "$N" "$SEED" > "$T/py-keys.tsv"
cut -f1 "$T/py-keys.tsv" > "$T/keys.txt"
(cd "$ROOT" && PWKO_BEOLSIK_READ="$T/keys.txt" PWKO_BEOLSIK_OUT="$T/rs-keys.tsv" \
  cargo test -q --release -p pwko --test oracle env_beolsik >/dev/null)
if ! cmp -s "$T/py-keys.tsv" "$T/rs-keys.tsv"; then
  diff "$T/py-keys.tsv" "$T/rs-keys.tsv" | head -20
  echo "pwko: pwko and the Python decoder decode fresh keys differently (seed $SEED)"; exit 1
fi
echo "pwko: 2-beolsik: the Python decoder re-made both recordings (11,172 syllables, 3,000 key strings) and decodes $N fresh key strings (seed $SEED) as pwko does"
