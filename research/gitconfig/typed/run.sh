#!/usr/bin/env bash
# Typed config values git dies on (lint's BadValue, OutOfRange, MergeAbort;
# crates/gitconfig/FINDINGS.md §10).
#
#   extract.py  keys git 2.52's sources read with git_config_bool/int/ulong/
#               bool_or_int (callbacks and repo_config_get_*), with the words
#               a callback accepts first          -> keys-git-2.52.tsv
#   battery.sh  50 everyday commands with -c KEY=nonsense and KEY=true: which
#               of them reject the value, naming the key -> battery-git-2.43.tsv
#   probe.py    43 values per key reached (31 more numbers for numeric keys),
#               on up to 4 of those commands, one of them a merge if any
#               (rejected by the parser, refused after parsing, killed by a
#               signal, or fine)
#   gen.py      the model (type, words, ranges, assert bounds, and what later
#               releases changed) must predict every probe of every version;
#               writes crates/gitconfig/src/lint/known.rs and
#               crates/gitconfig/tests/data/typed-keys-git-<version>.txt
#
# Measures the system git (2.43 here) and, if GIT_252 names one, a git 2.52.0
# binary (built from GIT_SRC with `make git NO_CURL=1 ...`; run with
# GIT_EXEC_PATH set to the build directory). Such a build has no dashed
# helper programs, so `git submodule` is unknown to it and
# help.autocorrect's delay would hang the probe: its 2.52 battery line is
# dropped. About 10 minutes per version.
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
repo="$(cd "$here/../../.." && pwd)"
SRC="${GIT_SRC:-/tmp/gitbuild/git-2.52.0}"
W="$(mktemp -d)"
python3 "$here/extract.py" "$SRC" > "$here/keys-git-2.52.tsv"
"$here/battery.sh" < "$here/keys-git-2.52.tsv" > "$here/battery-git-2.43.tsv"
python3 "$here/probe.py" "$here/keys-git-2.52.tsv" "$here/battery-git-2.43.tsv" "$W/probed-2.43.tsv"
runs=("2.43=$W/probed-2.43.tsv=$repo/crates/gitconfig/tests/data/typed-keys-git-2.43.txt")
if [ -n "${GIT_252:-}" ]; then
  export GIT_EXEC_PATH="$(dirname "$GIT_252")"
  GIT="$GIT_252" "$here/battery.sh" < "$here/keys-git-2.52.tsv" \
    | grep -v '^help\.autocorrect' > "$here/battery-git-2.52.tsv"
  GIT="$GIT_252" python3 "$here/probe.py" "$here/keys-git-2.52.tsv" \
    "$here/battery-git-2.52.tsv" "$W/probed-2.52.tsv"
  unset GIT_EXEC_PATH
  runs+=("2.52=$W/probed-2.52.tsv=$repo/crates/gitconfig/tests/data/typed-keys-git-2.52.txt")
fi
python3 "$here/gen.py" "$here/keys-git-2.52.tsv" "$repo/crates/gitconfig/src/lint/known.rs" "${runs[@]}"
rustfmt --edition 2024 "$repo/crates/gitconfig/src/lint/known.rs"
