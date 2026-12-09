#!/bin/sh
# Real SQLite against floatproof's model of SQLite's REAL <-> TEXT conversions
# (crates/floatproof/SQLITE.md section 8).
#
#   run.sh FLOATPROOF_BIN PROOFS_DIR
#
# 1. fetch.sh downloads the pinned 3.55.0 amalgamation and checks the ZIP's
#    SHA3-256 (as published on sqlite.org) and the SHA-256 of sqlite3.c.
# 2. The powerOfTen() tables re-extracted from that sqlite3.c equal
#    data/sqlite_pow10.txt.
# 3. harness.c is compiled with the amalgamation twice: the default build
#    (__uint128_t, __builtin_clzll) and -DSQLITE_DISABLE_INTRINSIC (portable
#    32-bit partial products).
# 4. Both builds give the model's answer on every value the certificate names
#    (R and I endpoints, their texts read back, Z and K cases, powers of two,
#    specials), on every row of corpus/f64_hard.tsv.gz (the value printed, both
#    shortest decimals read), on 10,000,000 seeded random bit patterns printed
#    with the default %!.17g and read back, and on 100,000,000 seeded random
#    "<d>e<p>" strings (1 to 19 digits, p in [-360, 339]) read with
#    sqlite3AtoF. Every 256th random input also goes through SQL
#    (CAST(? AS TEXT), CAST(? AS REAL)) and must agree with the direct call.
#
# Exit 2 with UNVERIFIED when there is no C compiler or the amalgamation cannot
# be downloaded (never a pass).
set -u
here=$(cd "$(dirname "$0")" && pwd)
bin=$1
proofs=$(cd "$2" && pwd)
crate=$(cd "$proofs/.." && pwd)
out=${TMPDIR:-/tmp}/floatproof-sqlite-gate
CC=${CC:-cc}
mkdir -p "$out"
if ! command -v "$CC" > /dev/null; then
  echo "UNVERIFIED: no C compiler ($CC); real-SQLite oracle not run"; exit 2
fi
src=$(sh "$here/fetch.sh" "$out/src")
st=$?
if [ $st -eq 2 ]; then
  echo "UNVERIFIED: cannot download the pinned SQLite 3.55.0 amalgamation"; exit 2
fi
[ $st -eq 0 ] || { echo "FAIL: amalgamation hash check"; exit 1; }
set -e
echo "gate: sqlite-amalgamation-3550000.zip and sqlite3.c have the pinned SHA3-256 / SHA-256"
python3 -I "$here/extract_tables.py" "$src" > "$out/pow10.txt"
cmp "$out/pow10.txt" "$crate/data/sqlite_pow10.txt"
echo "gate: powerOfTen() tables re-extracted from 3.55.0 equal data/sqlite_pow10.txt"

"$CC" -O2 -DSQLITE_AMALGAMATION_PATH="\"$src\"" -o "$out/h-default" "$here/harness.c" -lm &
p1=$!
"$CC" -O2 -DSQLITE_DISABLE_INTRINSIC -DSQLITE_AMALGAMATION_PATH="\"$src\"" -o "$out/h-portable" "$here/harness.c" -lm &
p2=$!
wait $p1
wait $p2
want="3.55.0 2026-12-07 14:18:39 c63252be05c68d554991a6c822b67595ea358916c16f2c27d1c611000e56a985"
for b in default portable; do
  [ "$("$out/h-$b" version)" = "$want" ] || { echo "FAIL: h-$b is not $want"; exit 1; }
done
echo "gate: harness built twice (default, SQLITE_DISABLE_INTRINSIC) against 3.55.0"

"$bin" sqlite-cert values "$proofs" > "$out/values.txt"
gzip -dc "$crate/corpus/f64_hard.tsv.gz" |
  awk -F'\t' '!/^#/ { print "R " $1; print "P " $2; if ($3 != $2) print "P " $3 }' > "$out/corpus.txt"
for set in values corpus; do
  "$bin" sqlite-cert lines < "$out/$set.txt" > "$out/$set.model"
  for b in default portable; do
    "$out/h-$b" lines < "$out/$set.txt" > "$out/$set.$b"
    cmp "$out/$set.model" "$out/$set.$b"
  done
  echo "gate: real SQLite (both builds) = model on $(wc -l < "$out/$set.txt") $set lines"
done

# Random inputs: the model and both builds print one summary line each; the
# FNV-1a digests (over every text, or every parsed bit pattern) must be equal.
field() { sed -n "s/.* $1=\([^ ]*\).*/\1/p" "$2"; }
"$bin" sqlite-cert render-digest 10000000 1 > "$out/render.model"
for b in default portable; do
  "$out/h-$b" render 10000000 1 > "$out/render.$b"
  [ "$(field fnv "$out/render.$b")" = "$(field fnv "$out/render.model")" ] ||
    { echo "FAIL: render digest ($b)"; cat "$out/render.model" "$out/render.$b"; exit 1; }
done
[ "$(field roundtrip_failures "$out/render.default")" = 0 ]
echo "gate: real SQLite (both builds) = model on 10,000,000 random %!.17g texts; every text reads back to its value"
pids=""
for s in 1 2 3 4; do
  ("$bin" sqlite-cert parse-digest 25000000 $s > "$out/parse.$s.model") &
  pids="$pids $!"
done
for p in $pids; do wait $p; done
for b in default portable; do
  pids=""
  for s in 1 2 3 4; do
    ("$out/h-$b" parse 25000000 $s > "$out/parse.$s.$b") &
    pids="$pids $!"
  done
  for p in $pids; do wait $p; done
  for s in 1 2 3 4; do
    [ "$(field fnv "$out/parse.$s.$b")" = "$(field fnv "$out/parse.$s.model")" ] ||
      { echo "FAIL: parse digest ($b, seed $s)"; exit 1; }
  done
done
echo "gate: real SQLite (both builds) = model on 100,000,000 random <d>e<p> inputs (summaries in $out/parse.*)"
