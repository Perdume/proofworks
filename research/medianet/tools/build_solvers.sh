#!/usr/bin/env bash
# Build the SAT tool chain used by research/medianet (and usable by other crates):
# kissat (solver, DRAT output), CaDiCaL (second solver, LRAT output), drat-trim and lrat-check
# (proof checkers, both from the drat-trim repository).
# Pinned commits so certificates are reproducible. Installs into ${PREFIX:-/tmp}.
#
#   tools/build_solvers.sh            # builds into /tmp/{kissat,cadical,drat-trim}
#   PREFIX=$HOME/sat tools/build_solvers.sh
set -euo pipefail
PREFIX="${PREFIX:-/tmp}"
KISSAT_REV=8af8e56f174b778aef3aa45af9f739b2a5f492c2
CADICAL_REV=e4d9bd93af444c6575a908a24da2c4130cb2a1c7
DRATTRIM_REV=2e3b2dc0ecf938addbd779d42877b6ed69d9a985

fetch() { # name url rev
  if [ ! -d "$PREFIX/$1/.git" ]; then git clone -q "$2" "$PREFIX/$1"; fi
  git -C "$PREFIX/$1" fetch -q origin "$3" 2>/dev/null || git -C "$PREFIX/$1" fetch -q --unshallow 2>/dev/null || true
  git -C "$PREFIX/$1" checkout -q "$3"
}
fetch kissat https://github.com/arminbiere/kissat.git "$KISSAT_REV"
fetch cadical https://github.com/arminbiere/cadical.git "$CADICAL_REV"
fetch drat-trim https://github.com/marijnheule/drat-trim.git "$DRATTRIM_REV"
(cd "$PREFIX/kissat" && ./configure >/dev/null && make -j"$(nproc)" >/dev/null)
(cd "$PREFIX/cadical" && ./configure >/dev/null && make -j"$(nproc)" >/dev/null)
(cd "$PREFIX/drat-trim" && make >/dev/null)
echo "kissat:    $PREFIX/kissat/build/kissat ($("$PREFIX/kissat/build/kissat" --version))"
echo "cadical:   $PREFIX/cadical/build/cadical ($("$PREFIX/cadical/build/cadical" --version))"
echo "drat-trim: $PREFIX/drat-trim/drat-trim, $PREFIX/drat-trim/lrat-check"
