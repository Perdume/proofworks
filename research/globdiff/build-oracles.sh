#!/usr/bin/env bash
# Build the two program oracles of crates/globdiff into $ORACLES (default
# /tmp/globdiff-oracles), from checksummed release tarballs:
#
#   git 2.56.1                     mirrors.edge.kernel.org
#   bash 5.3 + patches 001-020     mirrors.edge.kernel.org/gnu
#
# Prints the two binaries as `BASH=... GIT=...`. Needs a C toolchain, make,
# patch, and the network once; finished builds are reused.
#   research/globdiff/build-oracles.sh
#   python3 -I research/globdiff/gen.py --bash "$BASH" --git "$GIT"
set -euo pipefail
O=${ORACLES:-/tmp/globdiff-oracles}
mkdir -p "$O/src"

build_git() {
    local v=$1 sha=$2
    [ -x "$O/git-$v/bin/git" ] && return
    local tb="$O/src/git-$v.tar.xz"
    [ -f "$tb" ] || curl -sSfL --retry 3 -o "$tb" "https://mirrors.edge.kernel.org/pub/software/scm/git/git-$v.tar.xz"
    echo "$sha  $tb" | sha256sum -c --quiet
    rm -rf "$O/src/git-$v" && tar -xJf "$tb" -C "$O/src"
    make -C "$O/src/git-$v" -j"$(nproc)" prefix="$O/git-$v" NO_GETTEXT=1 NO_TCLTK=1 NO_PERL=1 NO_PYTHON=1 \
        NO_EXPAT=1 NO_OPENSSL=1 NO_CURL=1 NO_RUST=1 install > "$O/src/git-$v.log" 2>&1 \
        || { tail -20 "$O/src/git-$v.log" >&2; exit 1; }
}

build_bash() {
    [ -x "$O/bash-5.3/bin/bash" ] && return
    local tb="$O/src/bash-5.3.tar.gz" pd="$O/src/bash53-patches" i
    [ -f "$tb" ] || curl -sSfL --retry 3 -o "$tb" https://mirrors.edge.kernel.org/gnu/bash/bash-5.3.tar.gz
    echo "0d5cd86965f869a26cf64f4b71be7b96f90a3ba8b3d74e27e8e9d9d5550f31ba  $tb" | sha256sum -c --quiet
    mkdir -p "$pd"
    for i in $(seq -w 1 20); do
        [ -f "$pd/bash53-0$i" ] || curl -sSfL --retry 3 -o "$pd/bash53-0$i" "https://mirrors.edge.kernel.org/gnu/bash/bash-5.3-patches/bash53-0$i"
    done
    echo "67aa3c11559c91dde818a8466a6a0b312de5f42b0c3f6b90cdd61ec4b7c8fd4d  -" > "$pd/SHA256"
    cat "$pd"/bash53-0* | sha256sum -c --quiet "$pd/SHA256"
    rm -rf "$O/src/bash-5.3" && tar -xzf "$tb" -C "$O/src"
    (cd "$O/src/bash-5.3" && for i in "$pd"/bash53-0*; do patch -s -p0 < "$i"; done \
        && ./configure -q --prefix="$O/bash-5.3" > "$O/src/bash-5.3.log" 2>&1 \
        && make -s -j"$(nproc)" >> "$O/src/bash-5.3.log" 2>&1 && make -s install >> "$O/src/bash-5.3.log" 2>&1) \
        || { tail -20 "$O/src/bash-5.3.log" >&2; exit 1; }
}

build_git 2.56.1 f0b0bf89264b9bd2e1c640363e7529643989da76281600473c50745cd34a607f
build_bash
echo "BASH=$O/bash-5.3/bin/bash GIT=$O/git-2.56.1/bin/git"
