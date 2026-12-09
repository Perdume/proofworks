#!/usr/bin/env bash
# Which color.* keys make which git commands die on a value git does not
# read as a color (FINDINGS.md §9, lint's BadColor/ShortHexColor/
# UnknownGrepColor). For every slot that git 2.52's source parses with
# color_parse, plus a made-up slot per section, run the command that reads
# it with `-c KEY=nonsense` and print its exit status.
#
# Usage: ./slots.sh > slots.LOG.txt 2>&1
set -uo pipefail
export GIT_CONFIG_NOSYSTEM=1 HOME=/nonexistent GIT_AUTHOR_NAME=a GIT_AUTHOR_EMAIL=a@a \
  GIT_COMMITTER_NAME=a GIT_COMMITTER_EMAIL=a@a
W=$(mktemp -d)
git init -q "$W/bare.git" --bare
git init -q "$W/r" && cd "$W/r"
echo hello > a && git add a && git commit -q -m one && git push -q "$W/bare.git" HEAD:refs/heads/main
echo junk > untracked
git --version

try() { # SECTION-KEY-PREFIX "SLOTS" COMMAND...
  local prefix=$1 slots=$2; shift 2
  local line=""
  for s in $slots; do
    git -c "$prefix.$s=nonsense" "$@" >/dev/null 2>&1
    line+=" $s=$?"
  done
  local cmd="git $*"
  printf '%-18s %-30s%s\n' "$prefix" "${cmd//$W/\$W}" "$line"
}

try color.advice "hint reset madeup" status
try color.diff "context plain meta frag func old new commit whitespace oldMoved newMoved oldMovedDimmed oldMovedAlternative oldMovedAlternativeDimmed newMovedDimmed newMovedAlternative newMovedAlternativeDimmed contextDimmed oldDimmed newDimmed contextBold oldBold newBold madeup" log -1 -p
try diff.color "meta old madeup" log -1 -p
try color.decorate "branch remoteBranch tag stash HEAD grafted madeup" log -1 --decorate
try color.grep "context filename function lineNumber column match matchContext matchSelected selected separator madeup" log -1
try color.grep "lineNumber madeup" grep hello
try color.interactive "error header help plain prompt reset madeup" clean -n
try color.status "header added updated changed untracked noBranch unmerged localBranch remoteBranch branch madeup" status
try status.color "header added madeup" status
try color.branch "reset plain remote local current upstream worktree madeup" branch
try color.push "reset error madeup" push --dry-run "$W/bare.git" HEAD:refs/heads/x
# color.transport.* is read only when a push is rejected and stderr is a
# color terminal, so it exits 0 here.
try color.transport "reset rejected madeup" push --dry-run "$W/bare.git" HEAD:refs/heads/x
# color.blame.repeatedLines only warns.
try color.blame "repeatedLines madeup" blame a
try color.advice "hint" log -1
echo "(0: ignored, 128: died; a value git does read as a color exits 0 everywhere)"
git -c color.grep.lineNumber=red log -1 >/dev/null 2>&1; echo "control: color.grep.lineNumber=red log -> $?"
git -c 'color.diff.meta=#f80' log -1 -p >/dev/null 2>&1; echo "control: color.diff.meta=#f80 log -p -> $?"
git -c 'color.diff.meta=#ff8800' log -1 -p >/dev/null 2>&1; echo "control: color.diff.meta=#ff8800 log -p -> $?"
