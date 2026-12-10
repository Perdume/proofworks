#!/usr/bin/env bash
# Downloads the pinned oracle sources into DIR (default /tmp/hangulkit-data), reusing files
# already there, and fails if any hash differs:
#   - every file in SOURCES.sha256 (UnicodeData.txt, the es-hangul 2.4.0 and 1.5.0 npm packages),
#     with the packages unpacked to DIR/es-hangul-<version>/
#   - the es-hangul 2.4.0 source tree with its spec files (fetch_src.py, pinned tree digest)
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
dir="${1:-/tmp/hangulkit-data}"
mkdir -p "$dir"
grep -v '^#' "$here/SOURCES.sha256" | while read -r sum file url; do
  [ -n "$sum" ] || continue
  if [ ! -f "$dir/$file" ] || ! echo "$sum  $dir/$file" | sha256sum -c --status; then
    curl -sSfL -o "$dir/$file.tmp" "$url"
    mv "$dir/$file.tmp" "$dir/$file"
  fi
  echo "$sum  $dir/$file" | sha256sum -c --status || { echo "fetch: $file hash mismatch (upstream changed?)" >&2; exit 1; }
  case "$file" in
    es-hangul-*.tgz)
      v="${file%.tgz}"
      if [ ! -f "$dir/$v/package/dist/index.js" ]; then
        rm -rf "$dir/$v"; mkdir -p "$dir/$v"; tar xzf "$dir/$file" -C "$dir/$v"
      fi ;;
  esac
done
python3 "$here/fetch_src.py" "$dir"
echo "fetch: all sources present and verified in $dir"
