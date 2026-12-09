#!/bin/bash
# Which repositories does git include a file for, per includeIf condition?
#
#   ./probe.sh < patterns.txt > LOG-git-2.43.tsv
#   GIT=/path/to/git-2.52.0/git GIT_EXEC_PATH=... ./probe.sh < patterns.txt
#
# Layout under a fresh $HOME: work/proj (with remote origin
# https://example.com/x.git, branch master), work/deep/x/proj,
# workother/proj (work trees), work/bare.git and work/plainbare (bare).
# ~/.gitconfig holds `[includeIf "<condition>"] path = hit.cfg` and each
# repository is asked for the variable hit.cfg sets. One line per
# condition: the condition, then a tab and each repository that saw it.
set -u
GIT=${GIT:-git}
R=$(mktemp -d)
export HOME=$R/home GIT_CONFIG_NOSYSTEM=1 GIT_CEILING_DIRECTORIES=$R
mkdir -p "$HOME/work"
q() { "$GIT" "$@" >/dev/null 2>&1; }
q init -q -b master "$HOME/work/proj"
q init -q -b master "$HOME/work/deep/x/proj"
q init -q -b master --bare "$HOME/work/bare.git"
q init -q -b master --bare "$HOME/work/plainbare"
q init -q -b master "$HOME/workother/proj"
q -C "$HOME/work/proj" remote add origin https://example.com/x.git
printf '[test]\n\thit = yes\n' > "$HOME/hit.cfg"
repos="work/proj work/deep/x/proj workother/proj work/bare.git work/plainbare"
while IFS= read -r cond; do
  printf '[includeIf "%s"]\n\tpath = hit.cfg\n' "$cond" > "$HOME/.gitconfig"
  line="$cond"
  for r in $repos; do
    if [ "$("$GIT" -C "$HOME/$r" config --get test.hit 2>/dev/null)" = yes ]; then
      line="$line	$r"
    fi
  done
  printf '%s\n' "$line"
done
