#!/bin/sh
# Build the gronx v1.20.15 survey adapter into $OUT (default /tmp/r2/bin).
set -eu
HERE=$(cd "$(dirname "$0")" && pwd)
OUT=${OUT:-/tmp/r2/bin}
W=$(mktemp -d)
cp "$HERE/main.go" "$HERE/go.mod" "$W/"
cd "$W" && GOFLAGS=-mod=mod go mod tidy >/dev/null 2>&1 && go build -o "$OUT/gronx_adapter" .
rm -rf "$W"
echo "built $OUT/gronx_adapter"
