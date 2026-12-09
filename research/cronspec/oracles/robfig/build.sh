#!/bin/sh
# Build the robfig/cron v3.0.1 (+ gronx) oracle into $OUT (default /tmp/r2/bin).
set -eu
HERE=$(cd "$(dirname "$0")" && pwd)
OUT=${OUT:-/tmp/r2/bin}
W=$(mktemp -d)
cp "$HERE/main.go" "$HERE/go.mod" "$W/"
cd "$W" && GOFLAGS=-mod=mod go mod tidy >/dev/null 2>&1 && go build -o "$OUT/robfig_oracle" .
rm -rf "$W"
echo "built $OUT/robfig_oracle"
