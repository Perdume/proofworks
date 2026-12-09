#!/bin/bash
# Record which string-valued keys git checks against a list of words, and
# the words (FINDINGS.md section 12):
#   GIT_252=/path/to/git-2.52.0 ./run.sh   (a built source tree)
# About an hour on 4 vCPU: the fsck.* keys each run git fsck.
set -eu
cd "$(dirname "$0")"
keys=../keys/keys-git-2.52.txt typed=../typed/keys-git-2.52.tsv
for v in 2.43 2.52; do
  if [ $v = 2.52 ]; then export GIT=$GIT_252/git GIT_EXEC_PATH=$GIT_252; fi
  python3 battery.py $keys $typed battery-$v.tsv
  awk -F'\t' '!/^#/ && $2 != "" {print $1}' battery-$v.tsv > /tmp/dying-$v.txt
  python3 candidates.py "$GIT_252" $(cat /tmp/dying-$v.txt) > candidates-$v.tsv
  GIT_SRC=$GIT_252 python3 probe.py battery-$v.tsv candidates-$v.tsv probe-git-$v.tsv
done
python3 gen.py ../../../crates/gitconfig/src/lint/choices.rs probe-git-2.43.tsv probe-git-2.52.tsv
rustfmt --edition 2024 ../../../crates/gitconfig/src/lint/choices.rs
