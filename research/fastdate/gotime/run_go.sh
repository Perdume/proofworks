#!/usr/bin/env bash
# OP-10, the link to the real code: run Go's time package on the certificate's
# boundary cases and on 10 million generated cases, and compare with the Rust
# transcription (`fastdate gotime-model`). Part of `make -C crates/fastdate verify-full`.
#
#   research/fastdate/gotime/run_go.sh [TOOLCHAIN...]    # default: the installed go
#
# A TOOLCHAIN other than "local" (e.g. go1.27.5) is fetched by the go command
# (GOTOOLCHAIN=...) from proxy.golang.org. Without a Go toolchain the script
# prints UNVERIFIED and exits 0: the proof does not depend on it.
set -euo pipefail
HERE=$(cd "$(dirname "$0")" && pwd)
ROOT=$(cd "$HERE/../../.." && pwd)
BIN=$ROOT/target/release/fastdate
N=${GOTIME_RANDOM:-10000000}
SEED=${GOTIME_SEED:-1}
OUT=${TMPDIR:-/tmp}/fastdate-gotime
mkdir -p "$OUT"

if ! command -v go > /dev/null; then
  echo "gotime-go: UNVERIFIED (no Go toolchain; the comparison with real Go was not run)"
  exit 0
fi
[ -x "$BIN" ] || (cd "$ROOT" && cargo build -q --release -p fastdate)

python3 "$HERE/extract.py" --check --offline --goroot "$(go env GOROOT)"
"$BIN" gotime-boundaries > "$OUT/boundaries.txt"
"$BIN" gotime-model lines "$OUT/boundaries.txt" > "$OUT/model-boundaries.txt"
want=$("$BIN" gotime-model random "$N" "$SEED" | tail -n 1)
echo "gotime-go: model, $N random cases: $want"

toolchains=("$@")
[ ${#toolchains[@]} -gt 0 ] || toolchains=(local)
for tc in "${toolchains[@]}"; do
  exe="$OUT/harness-$tc"
  (cd "$HERE/harness" && GOTOOLCHAIN=$tc go build -o "$exe" .)
  ver=$(cd "$HERE/harness" && GOTOOLCHAIN=$tc go version | cut -d' ' -f3)
  "$exe" lines "$OUT/boundaries.txt" > "$OUT/go-boundaries-$tc.txt"
  if ! diff "$OUT/model-boundaries.txt" "$OUT/go-boundaries-$tc.txt" > "$OUT/diff-$tc.txt"; then
    echo "gotime-go: $ver differs from the model on boundary cases:"; head -20 "$OUT/diff-$tc.txt"; exit 1
  fi
  got=$("$exe" random "$N" "$SEED" 2> /dev/null | tail -n 1)
  if [ "$got" != "$want" ]; then
    echo "gotime-go: $ver random: $got, model: $want"; exit 1
  fi
  echo "gotime-go: $ver: $(grep -vc '^#' "$OUT/boundaries.txt") boundary cases identical to the model, $N random cases same sha256"
done
