#!/usr/bin/env bash
# Live differential for `make verify-full`: fresh corpora (not the committed
# one) through Intl.Segmenter (Node ICU, must be Unicode 17.0) and Python wcwidth
# 0.8.3, compared with the textmeasure binary.
#
#   oracle/live.sh BIN [COUNT [SEED...]]     default COUNT 200000, seeds 101 202 303
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
bin="$1"
count="${2:-200000}"
shift $(( $# > 1 ? 2 : 1 ))
seeds=("$@")
[ "${#seeds[@]}" -gt 0 ] || seeds=(101 202 303)
venv="${TEXTMEASURE_VENV:-/tmp/textmeasure-venv}"
if [ ! -x "$venv/bin/python3" ] || ! "$venv/bin/python3" -c 'import wcwidth, sys; sys.exit(wcwidth.list_versions()[-1] != "17.0.0")' 2>/dev/null; then
  rm -rf "$venv"
  python3 -m venv "$venv"
  "$venv/bin/python3" -m pip install -q --disable-pip-version-check --no-deps --only-binary=:all: -r "$here/requirements.txt"
fi
work="$(mktemp -d "${TMPDIR:-/tmp}/textmeasure-live.XXXXXX")"
trap 'rm -rf "$work"' EXIT
for seed in "${seeds[@]}"; do
  python3 -I "$here/corpus.py" "$count" "$seed" > "$work/c"
  node "$here/segment.js" < "$work/c" > "$work/i"
  "$venv/bin/python3" -I "$here/wcwidth_strings.py" < "$work/c" > "$work/w"
  out="$("$bin" selftest "$work/c" "$work/i" "$work/w")" || { echo "$out"; echo "live: seed $seed differs"; exit 1; }
  echo "seed $seed: $(tail -1 <<< "$out")"
done
