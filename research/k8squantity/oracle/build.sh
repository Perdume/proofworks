#!/usr/bin/env bash
# Build the apimachinery v0.37.3 oracle into research/k8squantity/oracle/bin/.
# Needs Go (the go.mod toolchain line fetches Go 1.26 if the local Go is older)
# and network access on the first run (module proxy).
set -euo pipefail
cd "$(dirname "$0")"
mkdir -p bin
go build -o bin/oracle .
echo "oracle: $(go list -m k8s.io/apimachinery) -> research/k8squantity/oracle/bin/oracle"
