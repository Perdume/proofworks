#!/bin/bash
# Reads each cases/*.gitconfig with git, go-git and the npm `ini` package and
# prints key="value" per reader (FINDINGS.md §4).
#
# Setup (network, outside the workspace; zero-dependency rule keeps the Go
# source as .txt):
#   mkdir -p /tmp/r5/go/gc && cd /tmp/r5/go && go mod init probe \
#     && go get github.com/go-git/go-git/v5@v5.19.4 \
#     && cp <repo>/research/gitconfig/thirdparty/gogit.go.txt gc/main.go \
#     && go build -o /tmp/r5/gogit ./gc
#   mkdir -p /tmp/r5/node && cd /tmp/r5/node && npm init -y && npm i ini@7.0.0 \
#     && cp <repo>/research/gitconfig/thirdparty/ini.js .
set -u
here="$(cd "$(dirname "$0")" && pwd)"
for f in "$here"/cases/*.gitconfig; do
  echo "=== $(basename "$f")"
  echo "git:    $("$here"/gitlist.sh "$f" 2>&1 | tr '\n' ' ')"
  echo "go-git: $(/tmp/r5/gogit "$f" 2>&1 | tr '\n' ' ')"
  echo "ini:    $(cd /tmp/r5/node && node ini.js "$f" 2>&1 | tr '\n' ' ')"
done
