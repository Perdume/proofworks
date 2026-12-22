#!/usr/bin/env bash
# Re-run the exhaustive searches behind RESULTS.md and compare with the
# witness files.
#
#   rerun.sh quick   the searches that take under about a minute each on 4
#                    cores (part of `make verify-full`)
#   rerun.sh all     every search whose witness file is committed (hours)
#
# For each witness file the search is repeated with the bound N it states
# (the "found by" command, with the program path replaced) and must report
# the same minimum degree. Exit 1 on any difference. An hdfast witness was
# found by the last of a chain of runs (`--lo LO`); the re-run drops `--lo`
# and enumerates every degree below N in one go.
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
bin="$("$here/build.sh")"
mode="${1:-quick}"
# name_w: seconds measured for the original run (see logs/), used by `quick`
quick_max=90
fail=0
n=0
for f in "$here"/witnesses/*.txt; do
  cmd="$(grep -m1 '^# found by:' "$f" | sed -e 's/^# found by: //' -e 's/  (.*$//')"
  secs="$(grep -m1 '^# found by:' "$f" | sed -n 's/.*, \([0-9.]*\) s)$/\1/p')"
  want="$(sed -n 's/^poly=.* degree=\([0-9]*\) .*/\1/p' "$f")"
  [ -n "$cmd" ] || continue
  prog="${cmd%% *}"
  case "$prog" in
    hdsearch | crtlog | zech | hdfast) ;;
    *) continue ;; # not from a search (e.g. dlog.py): nothing to repeat
  esac
  if [ "$mode" = quick ] && [ "${secs%.*}" -gt "$quick_max" ]; then
    continue
  fi
  args="${cmd#* }"
  args="$(printf '%s\n' "$args" | sed -e 's/ --lo [0-9]*//')"
  out="$("$bin/$prog" $args 2>/dev/null | grep '^RESULT' || true)"
  got="$(printf '%s\n' "$out" | sed -n 's/.* L_w=\([0-9]*\) .*/\1/p')"
  n=$((n + 1))
  if [ "$got" = "$want" ]; then
    echo "ok   $(basename "$f"): $prog $args -> L_w=$got"
  else
    echo "FAIL $(basename "$f"): $prog $args -> '${got:-none}', witness says $want"
    fail=1
  fi
done
echo "rerun ($mode): $n searches repeated"
exit $fail
