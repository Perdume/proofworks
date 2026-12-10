#!/bin/sh
# make harness-yy: fetch the pinned C sources, build the harness, run its gates.
# usage: run.sh PROOFS_DIR
set -eu
here=$(cd "$(dirname "$0")" && pwd)
proofs=$1
cc_bin=${CC:-cc}
if ! command -v "$cc_bin" > /dev/null 2>&1; then
	echo "harness-yy: UNVERIFIED (no C compiler '$cc_bin')"
	exit 0
fi
status=0
"$here/fetch.sh" || status=$?
if [ "$status" -ne 0 ]; then
	echo "harness-yy: UNVERIFIED (pinned C sources unavailable, fetch.sh exit $status)"
	[ "$status" -eq 2 ] && exit 0
	exit 1
fi
cd "$here"
${CARGO:-cargo} build -q --release
bin=target/release/floatproof-harness-c
$bin table
$bin cert "$proofs"
$bin random 1000000
$bin f32
echo "harness-yy: the pinned C code agrees with the certified yy models"
