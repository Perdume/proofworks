#!/usr/bin/env bash
# What `proofkit scan` takes for "the files of a working tree", against git.
#
#   research/proofkit/git-index.sh            compare, and print what was compared
#   research/proofkit/git-index.sh --record   also rewrite crates/proofkit/tests/data/git-index/
#
# 1. The index reader. Real git writes index files in every form the reader
#    claims to read (format versions 2, 3 and 4, SHA-1 and SHA-256 object ids,
#    cache-tree and untracked-cache extensions) and in one it must refuse (a
#    split index). `--record` stores each file next to the output of
#    `git ls-files`; tests/walk.rs reads both and needs no git.
# 2. The walk. In a working tree with ignored, force-added, negated and
#    nested-repository files, the files `proofkit scan` checks must be exactly
#    the files it would check with --no-ignore that git lists as tracked or as
#    untracked and not ignored.
#
# Needs git (2.36 or later for the SHA-256 repository) and a release build of
# proofkit. Works in a scratch directory; touches no git configuration.
set -euo pipefail

root="$(cd "$(dirname "$0")/../.." && pwd)"
proofkit="$root/target/release/proofkit"
data="$root/crates/proofkit/tests/data/git-index"
record=0
[ "${1:-}" = "--record" ] && record=1
[ -x "$proofkit" ] || { echo "build first: cargo build --release -p proofkit" >&2; exit 2; }

export GIT_CONFIG_GLOBAL=/dev/null GIT_CONFIG_NOSYSTEM=1 XDG_CONFIG_HOME=/nonexistent
export GIT_AUTHOR_NAME=proofkit GIT_AUTHOR_EMAIL=proofkit@example.invalid
export GIT_COMMITTER_NAME=proofkit GIT_COMMITTER_EMAIL=proofkit@example.invalid
export GIT_AUTHOR_DATE='2026-01-01T00:00:00Z' GIT_COMMITTER_DATE='2026-01-01T00:00:00Z'

work="$(mktemp -d)"
echo "git: $(git --version)"

# ---- 1. index files ----------------------------------------------------------

populate() {
  # Names of every length from 1 to 17 (every padding of a version 2 entry),
  # names that share long prefixes and names that share none (both ends of
  # version 4's prefix compression), bytes outside ASCII, and directories
  # whose names sort around '/'.
  local n name=""
  for n in $(seq 1 17); do name="${name}p"; : > "$name"; done
  mkdir -p a a-b a/deep conf $'donn\303\251es' "$(printf 'L%.0s' $(seq 1 200))" secret/deep
  : > a.c; : > a-b/x; : > a/deep/x; : > ab; : > Dockerfile; : > committed.env
  : > conf/app.toml; : > secret/kept.json; : > secret/deep/also.json; : > 'my file.csv'
  : > $'donn\303\251es/\303\251.json'
  : > "$(printf 'L%.0s' $(seq 1 200))/$(printf 'M%.0s' $(seq 1 200)).json"
  : > "$(printf 'L%.0s' $(seq 1 200))/z"
  for n in $(seq 1 40); do mkdir -p "tree/d$((n % 7))/e$((n % 3))"; : > "tree/d$((n % 7))/e$((n % 3))/f$n.json"; done
}

save() { # name, repository
  local name="$1" repo="$2"
  # The reader is asked through the walk: a tree where every file is ignored
  # and only what the index lists is checked. Here the lists are compared
  # directly, by the test; this script records them.
  git -C "$repo" ls-files -z | tr '\0' '\n' > "$work/$name.paths"
  cp "$repo/.git/index" "$work/$name.index"
  local version
  version="$(od -An -tu1 -j7 -N1 "$repo/.git/index" | tr -d ' ')"
  echo "index $name: version $version, $(wc -l < "$work/$name.paths") paths, $(wc -c < "$work/$name.index") bytes"
}

git init -q "$work/v2" && (cd "$work/v2" && populate && git add -A && git commit -q -m one)
save v2 "$work/v2"

git init -q "$work/v3" && (cd "$work/v3" && populate && git add -A && : > later.tf && git add -N later.tf && git update-index --skip-worktree ab)
save v3 "$work/v3"

git init -q "$work/v4" && (cd "$work/v4" && populate && git add -A && git commit -q -m one && git update-index --index-version 4 && git update-index --untracked-cache && git status >/dev/null && : > later.tf && git add -N later.tf)
save v4 "$work/v4"

git init -q --object-format=sha256 "$work/sha256" && (cd "$work/sha256" && populate && git add -A && git commit -q -m one)
save sha256 "$work/sha256"

git init -q "$work/split" && (cd "$work/split" && populate && git add -A && git update-index --split-index && : > more.json && git add more.json)
save split "$work/split"

if [ "$record" = 1 ]; then
  mkdir -p "$data"
  for name in v2 v3 v4 sha256 split; do cp "$work/$name.index" "$work/$name.paths" "$data/"; done
  echo "recorded: $data"
fi

# ---- 2. the walk -------------------------------------------------------------

tree="$work/tree"
git init -q "$tree"
(
  cd "$tree"
  printf '*.env\n/secret/\nbuild/\n!keep.env\n' > .gitignore
  mkdir -p conf secret/deep build sub/inner plain/nested
  printf 'FROM alpine\nUSER app\n' > Dockerfile
  printf 'A=1\n' > committed.env; printf 'A=1\n' > local.env; printf 'A=1\n' > keep.env
  printf 'a = 1\n' > conf/app.toml
  printf '*.json\n' > conf/.gitignore
  printf '{}\n' > conf/skip.json; printf '{}\n' > conf/forced.json
  printf '{}\n' > secret/kept.json; printf '{}\n' > secret/local.json; printf '{}\n' > secret/deep/also.json
  printf '{}\n' > build/out.json
  printf 'x = 1\n' > new.tf; printf 'x = 1\n' > later.tf
  printf 'a,b\n' > plain/nested/t.csv
  git add Dockerfile conf/app.toml .gitignore conf/.gitignore
  git add -f committed.env conf/forced.json secret/kept.json secret/deep/also.json
  git add -N later.tf
  # A repository inside the tree, with rules and an index of its own.
  git init -q sub
  printf '*.csv\n' > sub/.gitignore
  printf 'a,b\n' > sub/data.csv; printf 'a,b\n' > sub/forced.csv; printf '{}\n' > sub/x.json; printf '{}\n' > sub/inner/y.json
  git -C sub add -f forced.csv
  git -C sub add inner/y.json
)

listed() { # repository, prefix: what git tracks, and what it neither tracks nor ignores
  { git -C "$1" ls-files -z; git -C "$1" ls-files -z -o --exclude-standard; } | tr '\0' '\n' | sed "s|^|$2|"
}
{ listed "$tree" "" | grep -v '^sub/$'; listed "$tree/sub" "sub/"; } | sort -u > "$work/git.list"

scanned() { (cd "$tree" && "$proofkit" scan --json "$@" . | sed -n 's/^{"path":"\([^"]*\)".*/\1/p' | sort -u) || true; }
scanned > "$work/scan.list"
scanned --no-ignore > "$work/all.list"
comm -12 "$work/all.list" "$work/git.list" > "$work/expected.list"

if ! diff -u "$work/expected.list" "$work/scan.list"; then
  echo "FAIL: proofkit scan and git disagree about the files of the tree" >&2
  exit 1
fi
left_out="$(comm -23 "$work/all.list" "$work/scan.list" | tr '\n' ' ')"
echo "walk: $(wc -l < "$work/scan.list") files checked, the same as git lists; left out as ignored: $left_out"
echo "walk: checked: $(tr '\n' ' ' < "$work/scan.list")"
