#!/usr/bin/env bash
# Downloads every file in SOURCES.sha256 into DIR (default /tmp/unorm-data),
# reusing files already there, and fails if any hash differs.
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
dir="${1:-/tmp/unorm-data}"
mkdir -p "$dir"
grep -v '^#' "$here/SOURCES.sha256" | while read -r sum file url; do
  [ -n "$sum" ] || continue
  if [ ! -f "$dir/$file" ] || ! echo "$sum  $dir/$file" | sha256sum -c --status; then
    curl -sSfL --retry 3 -o "$dir/$file.tmp" "$url"
    mv "$dir/$file.tmp" "$dir/$file"
  fi
  echo "$sum  $dir/$file" | sha256sum -c --status || { echo "fetch: $file hash mismatch (upstream changed?)" >&2; exit 1; }
done
echo "fetch: all sources present and verified in $dir"
