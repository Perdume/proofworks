#!/usr/bin/env bash
# Reproduce every Track C Micro-PoC log. External code/data are fetched into $W (default /tmp/track-c),
# never into the repo. Needs: g++ with OpenMP, cargo, python3, network (PyPI, crates.io, GitHub, speleotrove).
# Full run ~25 min on 4 vCPU (the 2^32 sweeps dominate). Logs are written next to each probe.
set -euo pipefail
R=$(cd "$(dirname "$0")" && pwd); W=${W:-/tmp/track-c}; mkdir -p "$W"
pip install -q z3-solver==5.5.0.0 mpmath
# --- external inputs (pinned) ---
[ -d "$W/libfixmath" ] || git clone -q https://github.com/PetteriAimonen/libfixmath.git "$W/libfixmath"
git -C "$W/libfixmath" checkout -q e2d126ab65d460a6eca2b82e24978a3ec5d7e6eb
[ -d "$W/dectest" ] || { curl -sSfL -o "$W/dectest.zip" https://speleotrove.com/decimal/dectest.zip
  python3 -I -c "import zipfile,sys; zipfile.ZipFile(sys.argv[1]).extractall(sys.argv[2])" "$W/dectest.zip" "$W/dectest"; }
mkcrate() { # name dep main.rs
  [ -d "$W/$1" ] || cargo new -q --name "$1" "$W/$1"; (cd "$W/$1" && cargo add -q "$2" && cp "$3" src/main.rs && cargo build -q --release); }
# --- C1 fixcr ---
LFM=$W/libfixmath/libfixmath
g++ -O3 -march=native -fopenmp -DFIXMATH_NO_CACHE -I"$LFM" "$R/fixcr/probe_libfixmath.cpp" "$LFM"/fix16.c "$LFM"/fix16_sqrt.c "$LFM"/fix16_trig.c "$LFM"/fix16_exp.c -o "$W/probe_lfm"
g++ -O2 -DFIXMATH_NO_CACHE -I"$LFM" "$R/fixcr/probe_libfixmath_sin_small.cpp" "$LFM"/fix16.c "$LFM"/fix16_trig.c "$LFM"/fix16_sqrt.c -o "$W/probe_lfm_small"
{ "$W/probe_lfm"; "$W/probe_lfm_small"; } | tee "$R/fixcr/probe_libfixmath.log"
mkcrate probe_gmath g_math@=0.7.8 "$R/fixcr/probe_gmath.rs"; : > "$W/ties.txt"
{ for s in "sqrt 0 2147483648 1" "exp -786432 720896 1" "ln 1 2147483648 1" "sin -2147483648 2147483648 1" "atan -2147483648 2147483648 16"; do
    DUMP=1 "$W/probe_gmath/target/release/probe_gmath" $s 2>>"$W/ties.txt"; done
  echo "# near-tie re-check (inputs within 1e-5 ulp of a rounding midpoint, skipped above), mpmath 300-bit:"
  python3 -I "$R/fixcr/probe_gmath64_check.py" 16 < "$W/ties.txt"; } | tee "$R/fixcr/probe_gmath.log"
mkcrate probe_gmath64 g_math@=0.7.8 "$R/fixcr/probe_gmath64_emit.rs"
"$W/probe_gmath64/target/release/probe_gmath64" 2000000 2>"$W/gm64.err" | python3 -I "$R/fixcr/probe_gmath64_check.py" 32 | tee "$R/fixcr/probe_gmath64.log"; cat "$W/gm64.err" | tee -a "$R/fixcr/probe_gmath64.log"
# --- C2 dec754 ---
python3 -I "$R/dec754/probe_dectest.py" "$W/dectest" | tee "$R/dec754/probe_dectest.log"
mkcrate probe_rd rust_decimal@=1.43.0 "$R/dec754/probe_rust_decimal_emit.rs"
{ for mode in "" tie; do echo "# run: ${mode:-uniform random}"
    "$W/probe_rd/target/release/probe_rd" 400000 $mode 2>&1 >"$W/rd.txt"; python3 -I "$R/dec754/probe_rust_decimal.py" < "$W/rd.txt"; done; } | tee "$R/dec754/probe_rust_decimal.log"
mkcrate probe_dm decmathlib-rs@=0.4.0 "$R/dec754/probe_decmathlib_eval.rs"
python3 -I "$R/dec754/probe_decmathlib.py" "$W/dectest" "$W/probe_dm/target/release/probe_dm" 2>/dev/null | tee "$R/dec754/probe_decmathlib.log"
python3 -I -u "$R/dec754/probe_smt_recip.py" 60 | tee "$R/dec754/probe_smt_recip.log"
# --- C3 crdt ---
for rk in "2 2" "3 1" "3 2" "2 3"; do python3 -I "$R/crdt/probe_rga_explorer.py" $rk; done | tee "$R/crdt/probe_rga_explorer.log"
