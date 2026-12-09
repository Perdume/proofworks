#!/usr/bin/env bash
# Build the pinned google/robotstxt with its CMake build and link the
# robotsguard driver (gprobe.cc) against it.
#
#   research/robotsguard/oracle/build.sh [OUT_DIR]   (default /tmp/robotsguard-oracles)
#
# Needs git, cmake, a C++17 compiler and network access to github.com the
# first time. Prints the path of the gprobe binary on the last line.
set -euo pipefail
HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
. "$HERE/pins.env"
OUT="${1:-/tmp/robotsguard-oracles}"
mkdir -p "$OUT"
OUT="$(cd "$OUT" && pwd)"
SRC="$OUT/robotstxt-$ROBOTSTXT_COMMIT"
BIN="$OUT/build-$ROBOTSTXT_COMMIT"

if [ ! -x "$BIN/gprobe" ] || ! cmp -s "$HERE/gprobe.cc" "$SRC/gprobe.cc"; then
  if [ ! -d "$SRC/.git" ]; then
    rm -rf "$SRC"
    git init -q "$SRC"
    git -C "$SRC" fetch -q --depth 1 "$ROBOTSTXT_REPO" "$ROBOTSTXT_COMMIT"
    git -C "$SRC" -c advice.detachedHead=false checkout -q FETCH_HEAD
  fi
  [ "$(git -C "$SRC" rev-parse HEAD)" = "$ROBOTSTXT_COMMIT" ] || { echo "build.sh: $SRC is not at $ROBOTSTXT_COMMIT" >&2; exit 1; }
  git -C "$SRC" checkout -q -- CMakeLists.txt CMakeLists.txt.in
  # Pin the dependencies the upstream CMake build would take from master/main.
  sed -i "s/GIT_TAG master/GIT_TAG $ABSEIL_TAG/; s/GIT_TAG main/GIT_TAG $GOOGLETEST_TAG/; s/GIT_PROGRESS 1/GIT_PROGRESS 0/" "$SRC/CMakeLists.txt.in"
  cp "$HERE/gprobe.cc" "$SRC/gprobe.cc"
  printf '\nADD_EXECUTABLE(gprobe ./gprobe.cc)\nTARGET_LINK_LIBRARIES(gprobe robots-static ${robots_LIBS})\n' >> "$SRC/CMakeLists.txt"
  cmake -S "$SRC" -B "$BIN" -DCMAKE_BUILD_TYPE=Release -DROBOTS_INSTALL=OFF >"$OUT/cmake.log" 2>&1 \
    || { tail -30 "$OUT/cmake.log" >&2; exit 1; }
  cmake --build "$BIN" --target gprobe robots-main -j "$(nproc 2>/dev/null || echo 2)" >>"$OUT/cmake.log" 2>&1 \
    || { tail -30 "$OUT/cmake.log" >&2; exit 1; }
fi
echo "google/robotstxt@${ROBOTSTXT_COMMIT:0:12} (abseil $ABSEIL_TAG)"
echo "$BIN/gprobe"
