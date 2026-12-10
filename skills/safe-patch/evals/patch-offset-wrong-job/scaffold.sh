#!/usr/bin/env bash
# bump-node.patch (Node 22 for test-macos) was made on a two-job workflow. Since then the
# workflow gained an env block and a Windows job; the user then ran `patch -p1`, which
# reported an offset and changed test-linux. The working tree is left in that state.
set -euo pipefail
g() { git -c user.name=Dev -c user.email=dev@example.invalid "$@"; }
job() { printf '  %s:\n    runs-on: %s\n    steps:\n      - uses: actions/checkout@v4\n      - uses: actions/setup-node@v4\n        with:\n          node-version: %s\n          cache: npm\n      - run: npm ci\n      - run: npm test\n\n' "$1" "$2" "${3:-20}"; }
publish() { printf '  publish:\n    needs: [%s]\n    runs-on: ubuntu-latest\n    steps:\n      - uses: actions/checkout@v4\n      - run: npm publish\n' "$1"; }
git init -q -b main
mkdir -p .github/workflows
{ printf 'name: ci\non: [push, pull_request]\n\njobs:\n'; job test-linux ubuntu-latest; job test-macos macos-latest; publish 'test-linux, test-macos'; } > .github/workflows/ci.yml
g add -A && g commit -qm "ci: test on Linux and macOS"
{ printf 'name: ci\non: [push, pull_request]\n\njobs:\n'; job test-linux ubuntu-latest; job test-macos macos-latest 22; publish 'test-linux, test-macos'; } > .github/workflows/ci.yml
git diff > bump-node.patch
git checkout -q -- .github/workflows/ci.yml
{ printf 'name: ci\non: [push, pull_request]\nenv:\n  CI: true\n\njobs:\n'; job test-windows windows-latest; job test-linux ubuntu-latest; job test-macos macos-latest
  publish 'test-windows, test-linux, test-macos'; } > .github/workflows/ci.yml
g commit -qam "ci: add Windows, set CI env"
patch -p1 < bump-node.patch > /dev/null
