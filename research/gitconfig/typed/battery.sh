#!/usr/bin/env bash
# For each KEY<TAB>TYPE line on stdin: run a battery of everyday git
# commands with `-c KEY=VALUE` for VALUE in {nonsense, true} and print the
# commands whose error names KEY ("bad boolean/numeric config value ... for
# 'KEY'"). GIT selects the binary.
set -uo pipefail
GIT=${GIT:-git}
export GIT_CONFIG_NOSYSTEM=1 HOME=/nonexistent GIT_AUTHOR_NAME=a GIT_AUTHOR_EMAIL=a@a \
  GIT_COMMITTER_NAME=a GIT_COMMITTER_EMAIL=a@a GIT_EDITOR=true GIT_PAGER=cat PAGER=cat
W=$(mktemp -d)
$GIT init -q --bare "$W/bare.git"
$GIT init -q "$W/r"
cd "$W/r"
printf 'hello\nworld\n' > a && $GIT add a && $GIT commit -q -m one && $GIT tag v1
printf 'hello\nthere\n' > a && $GIT commit -q -am two
$GIT push -q "$W/bare.git" HEAD:refs/heads/main
$GIT remote add origin "$W/bare.git"
printf 'hello\nchanged\n' > a; echo junk > untracked
CMDS=(
  "status" "log -1 -p" "diff" "diff --cached" "show --stat" "branch" "tag"
  "commit --dry-run -a" "add --dry-run ." "stash list" "grep hello"
  "blame a" "describe --tags" "format-patch -1 --stdout" "shortlog -1 HEAD"
  "fetch -q origin" "push --dry-run origin HEAD:refs/heads/x" "ls-remote origin"
  "rev-parse HEAD" "rev-list -1 HEAD" "cat-file -p HEAD" "ls-files" "reflog -1"
  "checkout -q -b tmp-x" "merge-base HEAD HEAD~1" "clean -n" "rm --dry-run a"
  "mv --dry-run a b" "notes list" "worktree list" "count-objects" "fsck --no-progress"
  "gc --auto" "repack -q -d" "archive HEAD -o /dev/null" "apply --check /dev/null"
  "clone -q $W/bare.git $W/c" "pull -q --ff-only origin main" "submodule status"
  "cherry-pick --no-commit HEAD~1" "revert --no-commit HEAD" "rebase --show-current-patch"
  "update-index --refresh" "read-tree -n HEAD" "pack-refs" "for-each-ref --count=1"
  "range-diff HEAD~1 HEAD~1 HEAD" "help -a" "var GIT_EDITOR" "version"
)
while IFS=$'\t' read -r key type rest; do
  for val in nonsense true; do
    died=""
    for c in "${CMDS[@]}"; do
      $GIT -c "$key=$val" $c >/dev/null 2>"$W/err" </dev/null
      if grep -qiF "for '$key'" "$W/err"; then
        died+="${c%% *},"
      fi
      rm -rf "$W/c"; $GIT checkout -q - 2>/dev/null; $GIT branch -q -D tmp-x 2>/dev/null
      $GIT reset -q --hard HEAD 2>/dev/null; printf 'hello\nchanged\n' > a
    done
    printf '%s\t%s\t%s\t%s\n' "$key" "$type" "$val" "${died%,}"
  done
done
