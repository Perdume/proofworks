#!/usr/bin/env bash
# Fetch G449.k21 (Heule & Przybocki, 2026) at a pinned commit and check its SHA-256.
# The file is not redistributed in this repository (its repository carries no license).
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
out="$here/data/G449.k21"
commit=125bfda97ed1d336f84694de04dedcfb349c5164
sha=58a45c4e653ff63e0218e1dec988e0a532905969dda3fc7bf84a3c83874a3848
mkdir -p "$here/data"
if [ ! -s "$out" ]; then
  curl -fsSL --retry 3 "https://raw.githubusercontent.com/bprzybocki/G449/$commit/G449.k21" -o "$out.tmp"
  mv "$out.tmp" "$out"
fi
echo "$sha  $out" | sha256sum -c --quiet - || { echo "fetch_g449: checksum mismatch for $out" >&2; exit 1; }
echo "$out"
