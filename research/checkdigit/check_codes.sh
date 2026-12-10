#!/usr/bin/env bash
# check_codes.sh CHECKDIGIT_BIN
# Every code file codes/q<Q>_L<L>_<CLASSES>[_tag...].txt is checked twice:
#  - `checkdigit code` (Rust): q^(L-1) codewords, no single error undetected, and none of the classes
#    the name claims (T = adjacent transpositions, TW = + twin errors, all = + jump transpositions and
#    jump twins; a name with a `pairs` tag claims its classes on some position pairs only, so only the
#    word count and single errors are required);
#  - research/checkdigit/verify_code.py (Python, independent): the same undetected counts per class.
set -euo pipefail
bin=$1
here=$(cd "$(dirname "$0")" && pwd)
n=0
for f in "$here"/codes/q*_L*_*.txt; do
  base=$(basename "$f" .txt)
  q=${base#q}; q=${q%%_*}
  tag=$(echo "$base" | cut -d_ -f3)
  case "$tag" in
    all) cls=single,transposition,twin,jump-transposition,jump-twin ;;
    TW) cls=single,transposition,twin ;;
    T) cls=single,transposition ;;
    *) echo "check_codes: $base: unknown class tag '$tag'" >&2; exit 1 ;;
  esac
  case "$base" in *pairs*) cls=single ;; esac
  "$bin" code -q "$q" -c "$cls" --json "$f" > /tmp/checkdigit-code.json \
    || { cat /tmp/checkdigit-code.json; echo "check_codes: $base does not hold its claim ($cls)" >&2; exit 1; }
  # cross-check every class count with the Python checker
  py=$(python3 "$here/verify_code.py" "$q" "$f" || true)
  rs=$("$bin" code -q "$q" -c single,transposition,twin,jump-transposition,jump-twin --json "$f" || true)
  python3 - "$py" "$rs" "$base" <<'PY'
import json, sys
py, rs, base = sys.argv[1], json.loads(sys.argv[2]), sys.argv[3]
kv = dict(t.split('=') for t in py.split() if '=' in t)
r = {c['class']: c['undetected'] for c in rs['classes']}
pairs = [('single-undetected', 'single'), ('transposition-undetected', 'transposition'), ('twin-undetected', 'twin'),
         ('jump-transposition-undetected', 'jump-transposition'), ('jump-twin-undetected', 'jump-twin')]
for k, c in pairs:
    if kv[k] != r[c]:
        sys.exit(f"check_codes: {base}: {c} undetected python={kv[k]} rust={r[c]}")
if int(kv['words']) != rs['words']:
    sys.exit(f"check_codes: {base}: word count python={kv['words']} rust={rs['words']}")
PY
  n=$((n + 1))
done
echo "codes: $n code files hold their claims (checkdigit code == verify_code.py on every class count)"
