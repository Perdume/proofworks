#!/bin/sh
# Fetch the pinned C sources the harness compiles into vendor/ (not committed)
# and check their SHA-256. Exit 2 if the network or git is unavailable.
#
#   yyjson 0.13.0          6447536015f3d600f3d65323b10976103b337ca7 (= master be9bd74 for this code)
#   c_numconv_benchmark    bdacf3330e202d7ec3ae552419ea5772bae95dac (vendor/yy_double)
set -eu
here=$(cd "$(dirname "$0")" && pwd)
v="$here/vendor"
mkdir -p "$v"

fetch() { # dir url sha
	if [ ! -d "$v/$1/.git" ]; then
		rm -rf "$v/$1"
		git init -q "$v/$1"
		git -C "$v/$1" remote add origin "$2"
	fi
	if [ "$(git -C "$v/$1" rev-parse -q --verify HEAD 2>/dev/null || true)" != "$3" ]; then
		git -C "$v/$1" fetch -q --depth 1 origin "$3" || exit 2
		git -C "$v/$1" checkout -q FETCH_HEAD
	fi
}
command -v git > /dev/null || exit 2
fetch yyjson https://github.com/ibireme/yyjson 6447536015f3d600f3d65323b10976103b337ca7
fetch numconv https://github.com/ibireme/c_numconv_benchmark bdacf3330e202d7ec3ae552419ea5772bae95dac

cd "$v"
sha256sum -c --quiet <<'SUMS'
d2d58ef0a3b2267862dc363832c4f3185fd375aea933d5d3419d1a940d6ece2e  yyjson/src/yyjson.c
ef803cda5c06b8962face6dfa39c3284b3bcf3e73f4d7317664690cc779679ca  yyjson/src/yyjson.h
7825ebf54e522246b70c9da967a6fac95a01197e556fff8ed9533be3ef1dbe41  numconv/vendor/yy_double/yy_double.c
bbde4803bf9f97ac05dc76453e1653f0802bbc2f9e5619a9e2ff061c0df86845  numconv/vendor/yy_double/yy_double.h
SUMS
echo "harness-c: pinned yyjson 0.13.0 and yy_double.c sources present"
