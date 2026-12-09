#!/usr/bin/env bash
# Install the pinned oracle implementations (needs network once).
#   npm: axios 1.22.0, node-fetch 3.3.2 (data-uri-to-buffer 4.0.1), data-urls 8.0.0 (jsdom)
#   crates.io: data-url 0.3.2 (rust-url)
# System: python3 (urllib), php (data: wrapper), node (undici fetch), bun,
# Chromium through the preinstalled Playwright.
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
dir="${DUG_ORACLES:-${TMPDIR:-/tmp}/dug-oracles}"
mkdir -p "$dir"
if [ ! -f "$dir/node_modules/axios/package.json" ] || ! grep -q '"version": "1.22.0"' "$dir/node_modules/axios/package.json"; then
  (cd "$dir" && { [ -f package.json ] || npm init -y >/dev/null; } \
    && npm i --no-audit --no-fund --silent axios@1.22.0 node-fetch@3.3.2 data-urls@8.0.0)
fi
CARGO_TARGET_DIR="$dir/target" cargo build -q --release --manifest-path "$here/rust-data-url/Cargo.toml"
echo "oracles ready in $dir"
