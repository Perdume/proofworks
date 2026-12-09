#!/bin/sh
# Link floatproof's model, specification and certificates to the real zmij
# 1.0.23 code: generate the probe crate from the pinned tarball (mkprobe.py),
# build check/ in each requested configuration and run `zmij-link all`.
#
# usage: run.sh PROOFS_DIR [CONFIG...]
#   CONFIG: sse2 (x86_64 default), sse41 (-C target-feature=+sse4.1, the
#   shuffle-table writer), portable (--cfg miri: the scalar code that wasm32,
#   riscv64 and other targets compile), opt-s (opt-level "s": computed shift and
#   power-of-ten tables, digit-pair exponent writer), sse41-opt-s,
#   portable-opt-s. Default: sse2.
set -u
status=0
here=$(cd "$(dirname "$0")" && pwd)
proofs=$(cd "$1" && pwd)
shift
[ $# -gt 0 ] || set -- sse2
python3 -I "$here/mkprobe.py" "$here/probe" || exit 2
for c in "$@"; do
  flags=""; opt=3
  case $c in
    sse2) ;;
    sse41) flags="-C target-feature=+sse4.1" ;;
    portable) flags="--cfg miri" ;;
    opt-s) opt=s ;;
    sse41-opt-s) flags="-C target-feature=+sse4.1"; opt=s ;;
    portable-opt-s) flags="--cfg miri"; opt=s ;;
    *) echo "unknown configuration $c" >&2; exit 2 ;;
  esac
  echo "== zmij-link [$c]"
  (cd "$here/check" && RUSTFLAGS="$flags" CARGO_PROFILE_RELEASE_OPT_LEVEL=$opt CARGO_TARGET_DIR="$here/check/target/$c" \
    cargo build -q --release --offline) || { status=1; continue; }
  "$here/check/target/$c/release/zmij-link" all "$proofs" || status=1
done
exit $status
