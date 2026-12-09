#!/bin/bash
# Record the config keys git knows: `git help --config` from git 2.43 and
# a git 2.52.0 build, and what extract.py finds in the 2.52.0 sources.
#   GIT_252=/path/to/git-2.52.0 ./run.sh   (a built source tree)
set -eu
cd "$(dirname "$0")"
git help --config > keys-git-2.43.txt
GIT_EXEC_PATH="$GIT_252" "$GIT_252/git" help --config > keys-git-2.52.txt
python3 extract.py "$GIT_252" keys-git-2.43.txt keys-git-2.52.txt > keys-source-2.52.txt
wc -l keys-*.txt
python3 gen.py ../../../crates/gitconfig/src/lint/keys.rs keys-git-2.52.txt keys-git-2.43.txt keys-source-2.52.txt
rustfmt --edition 2024 ../../../crates/gitconfig/src/lint/keys.rs
# Then, with the crate built (cargo build --release -p gitconfig):
#   python3 ignored.py ../typed/battery-git-2.43.tsv ../color/slots.LOG.txt \
#     ../../../target/release/gitconfig > ignored-git-2.43.tsv
#   GIT=$GIT_252/git GIT_EXEC_PATH=$GIT_252 python3 ignored.py \
#     ../typed/battery-git-2.52.tsv ../color/slots.LOG.txt \
#     ../../../target/release/gitconfig > ignored-git-2.52.tsv
