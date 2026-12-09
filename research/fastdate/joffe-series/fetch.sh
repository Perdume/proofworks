#!/usr/bin/env bash
# Clones Joffe's two repositories at the pinned commits (SOURCES.md) into /tmp/joffe-src,
# re-derives the day-of-week transcription from the header, compiles the original C++
# functions against xcheck.cpp, and diffs their digests with the Rust transcriptions
# (`fastdate series-digest`). Needs network and g++. Not part of the build.
set -euo pipefail
HERE="$(cd "$(dirname "$0")" && pwd)"
ROOT="$(cd "$HERE/../../.." && pwd)"
SRC=${JOFFE_SRC:-/tmp/joffe-src}
FWC_SHA=41eb0be7a1a73cea512241c0a3a776ffe72bf720
FDB_SHA=e35f46b8e1a2d35433dc1b84f2ea02d9166b1602
mkdir -p "$SRC"
fetch() { # name sha
  if [ ! -d "$SRC/$1" ]; then git clone -q "https://github.com/benjoffe/$1.git" "$SRC/$1"; fi
  git -C "$SRC/$1" checkout -q "$2"
  echo "$1 at $(git -C "$SRC/$1" rev-parse HEAD)"
}
fetch fast-world-calendars "$FWC_SHA"
fetch fast-date-benchmarks "$FDB_SHA"
# the transcription is re-derived from the header and must be unchanged
python3 -I "$HERE/gen_dow.py" "$SRC/fast-world-calendars" "$ROOT" > /dev/null
git -C "$ROOT" diff --exit-code -- research/fastdate/joffe-series/dow_functions.tsv crates/fastdate/src/series/dow_table.rs \
  && echo "gen_dow.py: dow_functions.tsv and dow_table.rs reproduce"
# leap functions: the four in leap_tests.cpp verbatim, the article-only ones from the article text
W=/tmp/joffe-xcheck
mkdir -p "$W"
{
  echo '#include <stdint.h>'
  sed -n '/^inline bool isleap32_benjoffe/,/^}/p;/^inline bool u_isleap32_benjoffe/,/^}/p;/^inline bool isleap16_benjoffe/,/^}/p;/^inline bool isleap64_benjoffe/,/^}/p' \
    "$SRC/fast-date-benchmarks/benchmarks/leap_tests.cpp"
  cat "$HERE/leap_article.hpp"
} > "$W/leap_fns.hpp"
python3 -I "$HERE/xcheck_gen.py" > "$W/xcheck.cpp"
g++ -O2 -std=c++20 -I "$SRC/fast-world-calendars" -I "$SRC/fast-date-benchmarks" -I "$W" "$W/xcheck.cpp" -o "$W/xcheck"
"$W/xcheck" > "$W/cpp.tsv"
(cd "$ROOT" && cargo run -q --release -p fastdate --bin fastdate -- series-digest) > "$W/rust.tsv"
if diff "$W/cpp.tsv" "$W/rust.tsv"; then
  echo "xcheck: $(wc -l < "$W/cpp.tsv") functions; C++ originals and Rust transcriptions agree on 1,183,745 inputs each"
else
  echo "xcheck: DIFFERENCES above"
  exit 1
fi
