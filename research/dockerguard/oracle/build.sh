#!/usr/bin/env bash
# Build the buildkit parser oracle into research/dockerguard/oracle/bin/oracle.
# Needs go and network once (module download). The Go sources are kept as
# *.go.txt so the repository itself has no Go module (zero-dependency rule).
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
work="${DG_ORACLE_WORK:-/tmp/dockerguard-oracle}"
mkdir -p "$work" "$here/bin"
cp "$here/main.go.txt" "$work/main.go"
cp "$here/version.go.txt" "$work/version.go"
cp "$here/image.go.txt" "$work/image.go"
cp "$here/go.mod.txt" "$work/go.mod"
cd "$work"
GOFLAGS=-mod=mod go mod tidy >/dev/null 2>&1 || GOFLAGS=-mod=mod go get github.com/moby/buildkit@v0.35.1
GOFLAGS=-mod=mod go build -o "$here/bin/oracle" .
echo "oracle: $(go list -m github.com/moby/buildkit) built with $(go version | cut -d' ' -f3)"
