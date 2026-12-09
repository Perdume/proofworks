#!/usr/bin/env bash
# Regenerate the npm fixture lockfiles (crates/lockdiff/tests/data/npm/*.json)
# from the fixture projects in this directory:
#
#   research/lockdiff/fixtures/generate.sh OUT_DIR
#
# v1 by npm 6.14.18, v2 by npm 8.19.4, v3 by npm 12.2.3. Registry versions
# move, so the output is not byte-stable: the committed lockfiles are inputs,
# and only npm's reading of them (research/lockdiff/gen.py) is an oracle.
# npm 12 refuses git and remote tarball dependencies unless allowed
# (allow-git=none, allow-remote=none are its defaults), hence the flags.
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
out="$(mkdir -p "$1" && cd "$1" && pwd)"
work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT
gen() { # project npm-version out-name [extra flags]
  local project="$1" ver="$2" name="$3"
  shift 3
  rm -rf "${work:?}/$name"
  cp -R "$here/$project" "$work/$name"
  (cd "$work/$name" && npx --yes "npm@$ver" install --package-lock-only --ignore-scripts \
    --no-audit --no-fund "$@" >"$work/$name.log" 2>&1) || { cat "$work/$name.log"; exit 1; }
  cp "$work/$name/package-lock.json" "$out/$name.json"
  echo "$name.json  (npm $ver)"
}
for p in basic sources workspaces peers; do
  gen "$p" 6.14.18 "$p-v1"
  gen "$p" 8.19.4 "$p-v2"
  gen "$p" 12.2.3 "$p-v3" --allow-git=all --allow-remote=all
done
gen basic-old 12.2.3 basic-old-v3
