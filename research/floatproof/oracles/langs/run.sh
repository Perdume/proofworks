#!/bin/sh
# Run other languages' shortest float printers on the boundary-hard corpus and
# classify every output (check_langs.py). Pinned toolchains: Go via GOTOOLCHAIN
# (1.24.7 = Ryu, 1.26.12 = Dragonbox, 1.27.5 = uscale), Node 22, CPython 3.13,
# OpenJDK 21, libstdc++ of g++ 13. A printer whose toolchain is missing is
# reported UNVERIFIED, never as passing.
#
# usage: run.sh CORPUS_DIR [OUT_DIR]
set -u
here=$(cd "$(dirname "$0")" && pwd)
corpus=$(cd "$1" && pwd)
out=${2:-${TMPDIR:-/tmp}/floatproof-langs}
mkdir -p "$out"
in="$out/input.txt"
gzip -dc "$corpus/f64_hard.tsv.gz" | awk '!/^#/ {print "f64 " $1}' > "$in"
awk '!/^#/ {print "f32 " $1}' "$corpus/f32_hard.tsv" >> "$in"
names=""
run() { # name, command...
  n=$1; shift
  if "$@" < "$in" > "$out/$n.out.tmp" 2> "$out/$n.err"; then mv "$out/$n.out.tmp" "$out/$n.out"; else rm -f "$out/$n.out" "$out/$n.out.tmp"; echo "UNVERIFIED: $n failed (see $out/$n.err)" >&2; fi
  names="$names $n"
}
if command -v go > /dev/null; then
  for v in go1.24.7 go1.26.12 go1.27.5; do
    if (cd "$here/go" && GOTOOLCHAIN=$v GOFLAGS=-mod=mod go build -o "$out/langs-$v" . 2> "$out/build-$v.err"); then
      run "$v" "$out/langs-$v"
    else
      echo "UNVERIFIED: $v toolchain unavailable" >&2; names="$names $v"
    fi
  done
fi
command -v node > /dev/null && run node node "$here/node/print.js"
command -v python3 > /dev/null && run cpython python3 -I "$here/python/print.py"
if command -v javac > /dev/null && javac -d "$out" "$here/java/Print.java" 2> "$out/javac.err"; then
  run java java -cp "$out" Print
else names="$names java"; fi
if command -v g++ > /dev/null && g++ -std=c++17 -O2 -o "$out/print-cpp" "$here/cpp/print.cpp" 2> "$out/cpp.err"; then
  run libstdcxx "$out/print-cpp"
else names="$names libstdcxx"; fi
python3 -I "$here/check_langs.py" "$corpus" "$out" $names > "$out/table.md" || { cat "$out/table.md"; echo DRIFT; exit 1; }
cat "$out/table.md"
# The committed table must be reproduced line for line.
if grep -q UNVERIFIED "$out/table.md"; then
  echo "UNVERIFIED: a printer could not run (not counted as passing)"; exit 2
fi
sed -n '/^<!-- table/,/^<!-- \/table/p' "$here/RESULTS.md" | sed '1d;$d' > "$out/want.md"
if diff "$out/want.md" "$out/table.md" > "$out/diff.txt"; then echo VERIFIED; else cat "$out/diff.txt"; echo DRIFT; exit 1; fi
