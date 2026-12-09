#!/usr/bin/env bash
# verify-full oracle run for satkit (called by crates/satkit/Makefile):
#   1. SATLIB uf50/uuf50/uf100/uuf100 (1,000 each) and the first 10 of uf250/uuf250, pinned by
#      SHA-256 (SOURCES.sha256; drift fails).
#   2. satkit solves every instance (tests/satlib.rs dump) and writes models and binary DRAT.
#   3. Python checks every model against the clauses; drat-trim, built from its pinned source
#      with gcc, checks every UNSAT proof.
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
root="$(cd "$here/../.." && pwd)"
data="${SATKIT_DATA:-/tmp/satkit-data}"
jobs="${JOBS:-4}"
mkdir -p "$data"
cd "$data"
base=https://www.cs.ubc.ca/~hoos/SATLIB/Benchmarks/SAT/RND3SAT
for f in uf50-218 uuf50-218 uf100-430 uuf100-430 uf250-1065 uuf250-1065; do
  [ -s "$f.tar.gz" ] || curl -fsSL --retry 3 -o "$f.tar.gz" "$base/$f.tar.gz"
done
[ -s drat-trim.c ] || curl -fsSL --retry 3 -o drat-trim.c https://raw.githubusercontent.com/marijnheule/drat-trim/master/drat-trim.c
grep -v '^#' "$here/SOURCES.sha256" | sha256sum -c --quiet - || { echo 'satkit: pinned oracle inputs changed (drift)'; exit 1; }
[ -x drat-trim ] || gcc -O2 -o drat-trim drat-trim.c
rm -rf sel out && mkdir -p sel out
for f in uf50-218 uuf50-218 uf100-430 uuf100-430 uf250-1065 uuf250-1065; do
  mkdir -p "x-$f" && tar xzf "$f.tar.gz" -C "x-$f"
done
find x-uf50-218 x-uuf50-218 x-uf100-430 x-uuf100-430 -name '*.cnf' -exec cp {} sel/ \;
find x-uf250-1065 -name '*.cnf' | sort -V | head -10 | xargs -I{} cp {} sel/
find x-uuf250-1065 -name '*.cnf' | sort -V | head -10 | xargs -I{} cp {} sel/
echo "satkit: $(ls sel | wc -l) SATLIB instances"
( cd "$root" && SATKIT_SATLIB_IN="$data/sel" SATKIT_SATLIB_OUT="$data/out" \
    cargo test -q --release -p satkit --test satlib dump_for_external_checkers -- --nocapture | grep '^satlib dump' )
python3 "$here/check_models.py" "$data/out"
ls out/*.drat | sed 's/\.drat$//' | xargs -P "$jobs" -I{} sh -c \
  './drat-trim "sel/$(basename {}).cnf" "{}.drat" 2>&1 | tr -d "\\r" > "{}.trim"; grep -q "^s VERIFIED" "{}.trim" || echo "NOT VERIFIED {}"' > trim-fail.txt
n=$(ls out/*.drat | wc -l)
if [ -s trim-fail.txt ]; then cat trim-fail.txt; echo "satkit: drat-trim rejected $(wc -l < trim-fail.txt) of $n proofs"; exit 1; fi
echo "satkit: drat-trim verified all $n UNSAT proofs (binary DRAT)"
