#!/usr/bin/env bash
# Install everything `make verify-full` in crates/ignorespec needs into
# $ORACLES (default /tmp/ignorespec-oracles). Nothing here is a dependency of
# the crate: these are the reference (git) and the implementations it is
# compared with.
#
#   git 2.56.1 and 2.43.0       built from the kernel.org release tarballs
#   Python: pathspec, gitignore-parser, dulwich, pygit2 (bundles libgit2 1.9.7)
#   Node: ignore 7.0.17
#   Go harness: go-git v5.19.4, sabhiram/go-gitignore, git-pkgs/gitignore v1.4.0 (go.sum)
#   Rust harness: ignore 0.4.35, gix-ignore 0.25.0;  benchmark: ignore 0.4.35
#   Linux 6.19 .gitignore files and 100,000 paths for the benchmark
# and for the glob layer (research/ignorespec/glob):
#   bash 5.3 with patches 001-020    built from the ftp.gnu.org tarball + patches
#   Node: picomatch 4.0.7, micromatch 4.0.8, minimatch 11.0.12, fast-glob 3.3.3,
#         tinyglobby 0.2.17, glob 15.0.3;  Python: wcmatch 13.0
#   Go harness: doublestar v4.10.7 (go.sum);  Rust harness: glob 0.3.4, globset 0.4.22
#
# Needs a C toolchain and make, python3 with pip, node with npm, go, cargo,
# and the network once. Steps already done are skipped; rerun after a failure.
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
crate=$(cd "$here/../../crates/ignorespec" && pwd)
O=${ORACLES:-/tmp/ignorespec-oracles}
mkdir -p "$O/bin" "$O/src"

build_git() {
    local v=$1 sha=$2
    [ -x "$O/git-$v/bin/git" ] && return
    local tb="$O/src/git-$v.tar.xz"
    [ -f "$tb" ] || curl -sSfL -o "$tb" "https://mirrors.edge.kernel.org/pub/software/scm/git/git-$v.tar.xz"
    echo "$sha  $tb" | sha256sum -c --quiet
    rm -rf "$O/src/git-$v" && tar -xJf "$tb" -C "$O/src"
    make -C "$O/src/git-$v" -j"$(nproc)" prefix="$O/git-$v" NO_GETTEXT=1 NO_TCLTK=1 NO_PERL=1 NO_PYTHON=1 \
        NO_EXPAT=1 NO_OPENSSL=1 NO_CURL=1 install > "$O/src/git-$v.log" 2>&1 \
        || { tail -20 "$O/src/git-$v.log"; exit 1; }
}
build_git 2.56.1 f0b0bf89264b9bd2e1c640363e7529643989da76281600473c50745cd34a607f
build_git 2.43.0 5446603e73d911781d259e565750dcd277a42836c8e392cac91cf137aa9b76ec

[ -d "$O/py/pygit2" ] || python3 -m pip install -q --target "$O/py" \
    pathspec==1.1.1 gitignore-parser==0.1.13 dulwich==1.2.22 pygit2==1.21.0
[ -d "$O/node/node_modules/ignore" ] || (mkdir -p "$O/node" && cd "$O/node" \
    && echo '{"private":true}' > package.json && npm install -s --no-audit --no-fund ignore@7.0.17)
(cd "$here/impls/go" && go build -o "$O/bin/go-harness" .)

cargo_bin() {  # NAME SRC_DIR -> $O/bin/NAME
    local name=$1 src=$2 dir="$O/src/$1"
    mkdir -p "$dir/src"
    sed "s#@CRATE@#$crate#" "$src/Cargo.toml.txt" > "$dir/Cargo.toml"
    printf '\n[workspace]\n' >> "$dir/Cargo.toml"
    cp "$src/main.rs" "$dir/src/main.rs"
    (cd "$dir" && cargo build --release -q)
    cp "$dir/target/release/$(sed -n 's/^name = "\(.*\)"/\1/p' "$dir/Cargo.toml" | head -1)" "$O/bin/$name"
}
cargo_bin rs-harness "$here/impls/rs"
cargo_bin glob-rs-harness "$here/glob/impls/rs"

build_bash() {  # bash 5.3 + every official patch, as the glob oracle
    [ -x "$O/bash-5.3/bin/bash" ] && return
    local tb="$O/src/bash-5.3.tar.gz" pd="$O/src/bash53-patches" i
    [ -f "$tb" ] || curl -sSfL -o "$tb" https://ftp.gnu.org/gnu/bash/bash-5.3.tar.gz
    echo "0d5cd86965f869a26cf64f4b71be7b96f90a3ba8b3d74e27e8e9d9d5550f31ba  $tb" | sha256sum -c --quiet
    mkdir -p "$pd"
    for i in $(seq -w 1 20); do
        [ -f "$pd/bash53-0$i" ] || curl -sSfL -o "$pd/bash53-0$i" "https://ftp.gnu.org/gnu/bash/bash-5.3-patches/bash53-0$i"
    done
    echo "67aa3c11559c91dde818a8466a6a0b312de5f42b0c3f6b90cdd61ec4b7c8fd4d  -" > "$pd/SHA256"
    cat "$pd"/bash53-0* | sha256sum -c --quiet "$pd/SHA256"
    rm -rf "$O/src/bash-5.3" && tar -xzf "$tb" -C "$O/src"
    (cd "$O/src/bash-5.3" && for i in "$pd"/bash53-0*; do patch -s -p0 < "$i"; done \
        && ./configure -q --prefix="$O/bash-5.3" > "$O/src/bash-5.3.log" 2>&1 \
        && make -s -j"$(nproc)" >> "$O/src/bash-5.3.log" 2>&1 && make -s install >> "$O/src/bash-5.3.log" 2>&1) \
        || { tail -20 "$O/src/bash-5.3.log"; exit 1; }
}
build_bash
[ -d "$O/glob-node/node_modules/tinyglobby" ] || (mkdir -p "$O/glob-node" && cd "$O/glob-node" \
    && echo '{"private":true}' > package.json && npm install -s --no-audit --no-fund picomatch@4.0.7 \
    micromatch@4.0.8 minimatch@11.0.12 fast-glob@3.3.3 tinyglobby@0.2.17 glob@15.0.3)
[ -d "$O/py-glob/wcmatch" ] || python3 -m pip install -q --target "$O/py-glob" wcmatch==13.0
(cd "$here/glob/impls/go" && go build -o "$O/bin/go-glob-harness" .)
cargo_bin ignorespec-bench "$here/bench"
[ -f "$O/kernel/paths.txt" ] || "$here/bench/kernel.sh" "$O/kernel"

echo "oracles in $O:"
"$O/git-2.56.1/bin/git" --version
"$O/git-2.43.0/bin/git" --version
"$O/bash-5.3/bin/bash" -c 'echo bash $BASH_VERSION'
ls "$O/bin"
