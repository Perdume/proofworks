#!/usr/bin/env bash
# OP-10 (java.time), the link to the real code: run the installed JDK's java.time on
# the boundary cases and on 10 million generated cases, and compare with the Rust
# transcription (`fastdate javatime-model`). Part of `make -C crates/fastdate verify-full`.
#
#   research/fastdate/javatime/run_java.sh
#
# The model takes the leap test of the JDK's major version: textbook before 25,
# mask16 from 25 on (the two agree on every long; the certificate checks it).
# Without a JDK the script prints UNVERIFIED and exits 0: the proof does not depend on it.
set -euo pipefail
HERE=$(cd "$(dirname "$0")" && pwd)
ROOT=$(cd "$HERE/../../.." && pwd)
BIN=$ROOT/target/release/fastdate
N=${JAVATIME_RANDOM:-10000000}
SEED=${JAVATIME_SEED:-1}
OUT=${TMPDIR:-/tmp}/fastdate-javatime
mkdir -p "$OUT"

if ! command -v java > /dev/null || ! command -v javac > /dev/null; then
  echo "javatime-java: UNVERIFIED (no JDK; the comparison with real java.time was not run)"
  exit 0
fi
[ -x "$BIN" ] || (cd "$ROOT" && cargo build -q --release -p fastdate)

javac -d "$OUT/classes" "$HERE/Harness.java" 2> /dev/null
ver=$(java -XshowSettings:properties -version 2>&1 | sed -n 's/^ *java\.runtime\.version = //p')
major=${ver%%[.+-]*}
rule=()
[ "$major" -lt 25 ] && rule=(--jdk21)
harness() { java -cp "$OUT/classes" Harness "$@" 2> /dev/null; }

"$BIN" javatime-boundaries > "$OUT/boundaries.txt"
"$BIN" javatime-model lines "$OUT/boundaries.txt" "${rule[@]}" > "$OUT/model-boundaries.txt"
harness lines "$OUT/boundaries.txt" > "$OUT/java-boundaries.txt"
if ! diff "$OUT/model-boundaries.txt" "$OUT/java-boundaries.txt" > "$OUT/diff.txt"; then
  echo "javatime-java: JDK $ver differs from the model on boundary cases:"; head -20 "$OUT/diff.txt"; exit 1
fi
want=$("$BIN" javatime-model random "$N" "$SEED" "${rule[@]}" | tail -n 1)
echo "javatime-java: model (${rule[*]:-mask16}), $N random cases: $want"
got=$(harness random "$N" "$SEED" | tail -n 1)
if [ "$got" != "$want" ]; then
  echo "javatime-java: JDK $ver random: $got, model: $want"; exit 1
fi
other=$("$BIN" javatime-model random "$N" "$SEED" $([ ${#rule[@]} -gt 0 ] || echo --jdk21) | tail -n 1)
[ "$other" = "$want" ] || { echo "javatime-java: the two leap tests give different outputs: $other"; exit 1; }
echo "javatime-java: JDK $ver: $(grep -vc '^#' "$OUT/boundaries.txt") boundary cases identical to the model, $N random cases same sha256 (both leap tests)"
