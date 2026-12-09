#!/usr/bin/env bash
# Include-related findings (crates/gitconfig/FINDINGS.md §4, §5).
# Usage: ./includes.sh [path-to-go-module-with-go-git]  > includes.LOG.txt 2>&1
set -u
git --version
T=$(mktemp -d)
trap 'rm -rf "$T"' EXIT
export GIT_CONFIG_NOSYSTEM=1

echo
echo '## §5a git config -f with a valueless remote URL and a hasconfig: condition'
printf '[remote "o"]\n\turl\n[includeIf "hasconfig:remote.*.url:x"]\n\tpath = a\n' > "$T/c1"
(cd "$T" && git config -f c1 --includes --list); echo "exit $?"

echo
echo '## §5b every command in such a repository, with hasconfig: in ~/.gitconfig'
mkdir -p "$T/home"
printf '[includeIf "hasconfig:remote.*.url:https://github.com/work/**"]\n\tpath = ~/.gitconfig-work\n' > "$T/home/.gitconfig"
(cd "$T" && HOME="$T/home" git init -q r && printf '[remote "o"]\n\turl\n' >> r/.git/config)
for cmd in status log "rev-parse HEAD"; do
  (cd "$T/r" && HOME="$T/home" git $cmd >/dev/null 2>&1); echo "git $cmd: exit $?"
done

echo
echo '## §4 go-git ignores include.path (identity kept in an included file)'
mkdir -p "$T/h2"
printf '[include]\n\tpath = ~/.gitconfig-identity\n' > "$T/h2/.gitconfig"
printf '[user]\n\tname = Included Name\n\temail = inc@example.com\n' > "$T/h2/.gitconfig-identity"
echo "git:    $(cd "$T" && HOME="$T/h2" git config user.name) <$(cd "$T" && HOME="$T/h2" git config user.email)>"
if [ -n "${1:-}" ] && command -v go >/dev/null; then
  mkdir -p "$1/inc" && cp "$(dirname "$0")/thirdparty/gogit-include.go.txt" "$1/inc/main.go"
  gp=$(go env GOPATH) gc=$(go env GOCACHE) gm=$(go env GOMODCACHE)
  (cd "$1" && HOME="$T/h2" GOPATH="$gp" GOCACHE="$gc" GOMODCACHE="$gm" GOFLAGS=-mod=mod \
     go run ./inc 2>&1 | grep -v '^go: downloading' | sed 's/^/go-git: /')
else
  echo 'go-git: (skipped: pass a Go module that requires github.com/go-git/go-git/v5)'
fi
