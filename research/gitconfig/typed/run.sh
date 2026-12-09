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
#   gen.py      the model (type + words) must predict every probe; writes
#               crates/gitconfig/src/lint/known.rs and
#               crates/gitconfig/tests/data/typed-keys-git-2.43.txt
#
# Needs a git source tree (GIT_SRC, default /tmp/gitbuild/git-2.52.0) and
# the git binary to measure (GIT, default git). About 10 minutes.
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
repo="$(cd "$here/../../.." && pwd)"
SRC="${GIT_SRC:-/tmp/gitbuild/git-2.52.0}"
W="$(mktemp -d)"
python3 "$here/extract.py" "$SRC" > "$here/keys-git-2.52.tsv"
"$here/battery.sh" < "$here/keys-git-2.52.tsv" > "$here/battery-git-2.43.tsv"
python3 "$here/probe.py" "$here/keys-git-2.52.tsv" "$here/battery-git-2.43.tsv" "$W/probed.tsv"
python3 "$here/gen.py" "$here/keys-git-2.52.tsv" "$W/probed.tsv" \
  "$repo/crates/gitconfig/src/lint/known.rs" \
  "$repo/crates/gitconfig/tests/data/typed-keys-git-2.43.txt"
rustfmt --edition 2024 "$repo/crates/gitconfig/src/lint/known.rs"
