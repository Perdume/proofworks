#!/bin/sh
# Gate harness-intconv (crates/floatproof Makefile, verify-full).
#
#   sh run.sh [N]     N random arguments per function (default 100000000)
#
# 1. Builds the harness with the pinned compiler_builtins 0.1.160 (Cargo.lock
#    holds the tarball's SHA-256; cargo checks it) and checks that the source
#    the transcription was written from is the file that was compiled.
# 2. If the toolchain has rust-src, reports whether its in-tree copy of
#    conv.rs differs from 0.1.160 by more than the known `use` line.
# 3. Runs the harness: pinned crate, the toolchain's own symbols and `as`
#    against the transcription and the specification.
set -eu
here=$(cd "$(dirname "$0")" && pwd)
cd "$here"
RUSTC_BOOTSTRAP=1 cargo build -q --release --locked
src=$(ls -d "${CARGO_HOME:-$HOME/.cargo}"/registry/src/*/compiler_builtins-0.1.160 2>/dev/null | head -n 1)
[ -n "$src" ] || { echo "harness-intconv: compiler_builtins 0.1.160 source not found in the cargo registry"; exit 1; }
echo "4772400a789a28c1210902a014b44137710f4ef5f583a52f21dca166cb3daca3  $src/src/float/conv.rs" | sha256sum -c --quiet
echo "harness-intconv: compiled source is the transcribed one (conv.rs sha256 4772400a...)"
tree="$(rustc --print sysroot)/lib/rustlib/src/rust/library/compiler-builtins/compiler-builtins/src/float/conv.rs"
if [ -f "$tree" ]; then
  # the in-tree copy differs from 0.1.160 only in its imports
  d=$(diff "$src/src/float/conv.rs" "$tree" | grep '^[<>]' | grep -v '^[<>] use ' || true)
  if [ -z "$d" ]; then
    echo "harness-intconv: $(rustc --version | cut -d' ' -f1-2) in-tree conv.rs equals 0.1.160 apart from use lines"
  else
    echo "harness-intconv: $(rustc --version | cut -d' ' -f1-2) in-tree conv.rs DIFFERS from 0.1.160 beyond use lines:"
    echo "$d" | head -n 20
    exit 1
  fi
else
  echo "harness-intconv: no rust-src component; in-tree copy not compared (rustup component add rust-src)"
fi
./target/release/floatproof-intconv-harness "${1:-100000000}"
