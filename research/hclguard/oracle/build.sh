#!/usr/bin/env bash
# Build the hashicorp/hcl v2.25.0 + go-cty v1.19.0 oracles into ./bin.
# Needs go (1.24+) and network for the first module download.
#   bin/hclo   LEX/PARSE/EVAL fields per hex document (oracle.go.txt)
#   bin/numo   math/big.Float operations (numo.go.txt)
#   bin/nfco   x/text NFC (nfco.go.txt)
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
work="$(mktemp -d /tmp/hclguard-oracle.XXXXXX)"
trap 'rm -r "$work"' EXIT
cp "$here/go.mod.txt" "$work/go.mod"
cp "$here/go.sum.txt" "$work/go.sum"
for tool in oracle numo nfco; do
  mkdir -p "$work/$tool"
  cp "$here/$tool.go.txt" "$work/$tool/main.go"
done
mkdir -p "$here/bin"
cd "$work"
GOFLAGS=-mod=mod go mod tidy >/dev/null 2>&1 || true
go build -o "$here/bin/hclo" ./oracle
go build -o "$here/bin/numo" ./numo
go build -o "$here/bin/nfco" ./nfco
echo "hclguard oracles built in $here/bin"
