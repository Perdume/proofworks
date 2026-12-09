#!/usr/bin/env bash
# Check out the official editorconfig-core-test fixtures at the pinned commit
# (scripts/oracle-pins.env: SUITE_EC_CORE) into research/round24/ec/core-test/,
# and install the pinned Python core (requirements.txt) into .venv/.
# Then: .venv/bin/python3 -I gen.py
set -euo pipefail
HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
. "$HERE/../../../scripts/oracle-pins.env"
repo="${SUITE_EC_CORE%@*}" sha="${SUITE_EC_CORE#*@}"
rm -rf "$HERE/core-test"
git init -q "$HERE/core-test"
git -C "$HERE/core-test" fetch -q --depth 1 "https://github.com/$repo" "$sha"
git -C "$HERE/core-test" -c advice.detachedHead=false checkout -q FETCH_HEAD
python3 -m venv "$HERE/.venv"
"$HERE/.venv/bin/python3" -m pip install -q --no-deps --only-binary=:all: -r "$HERE/requirements.txt"
echo "done: core-test@${sha:0:12}, $("$HERE/.venv/bin/python3" -m pip freeze | tr '\n' ' ')"
