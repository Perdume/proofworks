#!/bin/sh
# Real Go against floatproof's model of Go's uscale printing and parsing
# (crates/floatproof/GOUSCALE.md). Pinned toolchain go1.27.5 via GOTOOLCHAIN.
#
#   run_go.sh FLOATPROOF_BIN PROOFS_DIR [quick|full]
#
# 1. The toolchain's uscale.go, pow10tab.go, ftoa.go and atof.go have the
#    pinned SHA-256 (the files the model transcribes).
# 2. pow10Tab re-extracted from that source equals data/go_pow10tab.txt.
# 3. Every value the certificates name (X, I and parse window lines) and
#    1,000,000 seeded random inputs per width (printing, reading back each
#    output, parsing random d*10^p): real strconv = model.
# 4. (full) All 2^31 - 2^23 - 1 positive finite f32: FNV-1a digests of real
#    FormatFloat(x, 'e', -1, 32) per 2^24 patterns equal the model's (which
#    equals the certified zmij model), and ParseFloat reads every output back.
#
# Exit 2 with UNVERIFIED when go or the toolchain is missing (never a pass).
set -u
here=$(cd "$(dirname "$0")" && pwd)
bin=$1
proofs=$(cd "$2" && pwd)
mode=${3:-full}
crate=$(cd "$proofs/.." && pwd)
v=go1.27.5
out=${TMPDIR:-/tmp}/floatproof-gouscale
mkdir -p "$out"
if ! command -v go > /dev/null; then
  echo "UNVERIFIED: no go command (real-Go oracle not run)"; exit 2
fi
if ! goroot=$(cd "$out" && GOTOOLCHAIN=$v go env GOROOT 2> "$out/toolchain.err"); then
  echo "UNVERIFIED: toolchain $v unavailable (see $out/toolchain.err)"; exit 2
fi
set -e
(cd "$goroot/src/internal/strconv" && sha256sum -c --quiet) <<EOF
bd6b0f22f08b35182c18103b1dad93590bb54f007da1eda908daf44f4331a8b8  uscale.go
aae7690406fa6f2295cdc98d5a164a2ecd97ad92d5b828ca418c78ba2a48fe36  pow10tab.go
93b2dbb223f9c8928ab3c3b6f44a74de0378cf64f56e978c3431c9554de5d9be  ftoa.go
b3322257fd15836b2ed9355599a767915382c040665391e01a6af35548b9b643  atof.go
EOF
echo "gate: $v internal/strconv uscale.go, pow10tab.go, ftoa.go, atof.go have the pinned SHA-256"
python3 -I "$here/extract_pow10tab.py" "$goroot" "$out/pow10tab.txt"
cmp "$out/pow10tab.txt" "$crate/data/go_pow10tab.txt"
echo "gate: pow10Tab re-extracted from $v equals data/go_pow10tab.txt"
(cd "$here/go" && GOTOOLCHAIN=$v GOFLAGS=-mod=mod go build -o "$out/gouscale-go" .)
"$bin" gouscale-cert values "$proofs" > "$out/values.txt"
"$out/gouscale-go" check < "$out/values.txt"
"$bin" gouscale-cert random 1000000 > "$out/random.txt"
"$out/gouscale-go" check < "$out/random.txt"
echo "gate: real $v strconv = model on every certificate value and 6,000,000 random lines"
if [ "$mode" = full ]; then
  "$bin" gouscale-cert f32-all "$out/model-f32.digest"
  "$out/gouscale-go" f32all > "$out/go-f32.digest"
  cmp "$out/model-f32.digest" "$out/go-f32.digest"
  echo "gate: real $v FormatFloat = model on all positive finite f32 (128 digests), every output reads back"
fi
