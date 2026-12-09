#!/usr/bin/env bash
# `make platforms-live` (crates/textmeasure): fresh platform corpora through
# the pinned oracles (npm ci of package-lock.json, CPython codecs) and
# textmeasure's corpus comparisons on them.
#
#   research/textmeasure/platforms/live.sh COUNT SEED...
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
count=${1:?usage: live.sh COUNT SEED...}
shift
(cd "$here" && npm ci --ignore-scripts --no-audit --no-fund --loglevel=error)
for seed in "$@"; do
  d=$(mktemp -d)
  python3 -I "$here/corpus.py" "$count" "$seed" > "$d/platform_corpus.jsonl"
  (cd "$here" && node x_oracle.js v3 < "$d/platform_corpus.jsonl" > "$d/x_twitter_text.txt")
  (cd "$here" && node sms_oracle.js < "$d/platform_corpus.jsonl" > "$d/sms_calculators.txt")
  python3 -I "$here/legacy_python.py" < "$d/platform_corpus.jsonl" > "$d/legacy_python.txt"
  echo "platforms-live: seed $seed, $count strings"
  if ! TEXTMEASURE_PLATFORM_DATA="$d" cargo test -q --release -p textmeasure --test platforms -- \
    x_matches_twitter_text_on_corpus sms_matches_calculators legacy_matches_python_codecs \
    x_fit_never_exceeds_and_keeps_urls_whole --nocapture > "$d/test.log" 2>&1; then
    grep -vE '^\s*$' "$d/test.log" | tail -40
    echo "platforms-live: seed $seed FAILED (oracle output kept in $d)"
    exit 1
  fi
  grep -oE 'sms: .*|test result.*' "$d/test.log"
  rm -rf "$d"
done
