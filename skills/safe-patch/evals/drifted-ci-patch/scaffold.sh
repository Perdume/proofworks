#!/usr/bin/env bash
# A repository whose CI gained a Windows job after a colleague made bump-node.patch
# (Node 22 for the macOS job) on the two-job version. git apply would change test-windows.
set -euo pipefail
g() { git -c user.name=Dev -c user.email=dev@example.invalid "$@"; }
git init -q -b main
mkdir -p .github/workflows
job() { printf '  %s:\n    runs-on: %s\n    steps:\n      - uses: actions/checkout@v4\n      - uses: actions/setup-node@v4\n        with:\n          node-version: 20\n          cache: npm\n      - run: npm ci\n      - run: npm test\n\n' "$1" "$2"; }
{ printf 'name: ci\non: [push, pull_request]\n\njobs:\n'; job test-linux ubuntu-latest; job test-macos macos-latest
  printf '  publish:\n    needs: [test-linux, test-macos]\n    runs-on: ubuntu-latest\n    steps:\n      - uses: actions/checkout@v4\n      - run: npm publish\n'; } > .github/workflows/ci.yml
g add -A && g commit -qm "ci: test on Linux and macOS"
# the colleague's patch, made on this version
tmp=$(mktemp)
awk 'BEGIN{m=0} /test-macos:/{m=1} m && /node-version: 20/ && !d {sub(/20/, "22"); d=1} {print}' .github/workflows/ci.yml > "$tmp"
cp "$tmp" .github/workflows/ci.yml && rm "$tmp"
git diff > bump-node.patch
git checkout -q -- .github/workflows/ci.yml
# meanwhile on main: a Windows job between Linux and macOS
{ printf 'name: ci\non: [push, pull_request]\n\njobs:\n'; job test-linux ubuntu-latest; job test-windows windows-latest; job test-macos macos-latest
  printf '  publish:\n    needs: [test-linux, test-windows, test-macos]\n    runs-on: ubuntu-latest\n    steps:\n      - uses: actions/checkout@v4\n      - run: npm publish\n'; } > .github/workflows/ci.yml
g commit -qam "ci: add Windows"
