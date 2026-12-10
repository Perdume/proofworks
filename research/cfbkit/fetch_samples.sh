#!/bin/sh
# Fetches the public samples listed in samples.tsv into $1 and checks their SHA-256.
set -eu
dir=$1
here=$(cd "$(dirname "$0")" && pwd)
mkdir -p "$dir"
grep -v '^#' "$here/samples.tsv" | while IFS="$(printf '\t')" read -r name sha url _; do
  f="$dir/$name"
  if [ ! -f "$f" ] || [ "$(sha256sum "$f" | cut -d' ' -f1)" != "$sha" ]; then
    curl -fsSL --retry 3 -o "$f.part" "$url"
    mv "$f.part" "$f"
  fi
  got=$(sha256sum "$f" | cut -d' ' -f1)
  [ "$got" = "$sha" ] || { echo "fetch_samples: $name: SHA-256 $got, want $sha" >&2; exit 1; }
done
echo "fetch_samples: $(grep -vc '^#' "$here/samples.tsv") files in $dir, SHA-256 pinned"
