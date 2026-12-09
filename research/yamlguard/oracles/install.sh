#!/usr/bin/env bash
# Install the pinned YAML parsers that research/yamlguard compares against:
#   bin/fy-tool   libfyaml (C, CMake build)
#   ref/          the YAML reference parser (JavaScript, generated from the spec)
#   node/         eemeli/yaml and the reference parser's dependency (npm ci)
# Needs git, cmake, a C compiler, node + npm, and network on the first run.
set -euo pipefail
cd "$(dirname "$0")"
. ./pins.env

fetch() { # owner/repo@sha dest
  local repo="${1%@*}" sha="${1#*@}" dest="$2"
  if [ "$(git -C "$dest" rev-parse HEAD 2>/dev/null)" != "$sha" ]; then
    rm -rf "$dest"
    git init -q "$dest"
    git -C "$dest" fetch -q --depth 1 "https://github.com/$repo" "$sha"
    git -C "$dest" -c advice.detachedHead=false checkout -q FETCH_HEAD
  fi
}

fetch "$LIBFYAML" src/libfyaml
if [ ! -x bin/fy-tool ] || [ "$(cat bin/.pinned 2>/dev/null)" != "$LIBFYAML" ]; then
  rm -rf build/libfyaml bin
  mkdir -p build/libfyaml bin
  (cd build/libfyaml && cmake -DCMAKE_BUILD_TYPE=Release -DBUILD_TESTING=OFF ../../src/libfyaml >/dev/null \
    && make -j"$(nproc 2>/dev/null || echo 2)" fy-tool >/dev/null)
  cp build/libfyaml/fy-tool bin/fy-tool
  cp -P build/libfyaml/libfyaml.so* bin/ 2>/dev/null || true
  echo "$LIBFYAML" > bin/.pinned
fi

fetch "$REFPARSER" ref
(cd node && { [ -d node_modules ] || npm ci --ignore-scripts --no-audit --no-fund --loglevel=error; })

echo "oracles: libfyaml ${LIBFYAML#*@} (bin/fy-tool), reference parser ${REFPARSER#*@} (ref/), node $(cd node && node -e 'const l=require("./package-lock.json");console.log(["yaml","ingy-prelude"].map(n=>n+"@"+l.packages["node_modules/"+n].version).join(" "))')"
