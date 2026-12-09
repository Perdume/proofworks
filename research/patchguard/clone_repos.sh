#!/usr/bin/env bash
# Shallow-clone the repositories in repos.txt (301 commits each) for
# `make history-ext`. Needs network.
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
D="${TMPDIR:-/tmp}/pg-repos"
mkdir -p "$D"
while read -r url; do
  n="$(basename "$url")"
  [ -d "$D/$n" ] || git clone -q --depth 301 "$url" "$D/$n"
done < "$here/repos.txt"
