#!/bin/sh
# Build the C harness from the pinned SwiftDtoa.cpp (6.2.4) into $1 (default ./swiftdtoa-c).
set -e
here=$(cd "$(dirname "$0")" && pwd)
v=$here/../vendor/swift-6.2.4
(cd "$v" && sha256sum -c --quiet) <<SUMS
1cdf7d33001fd05a5f98f63b78fe4c7140176c69f3615f293e484b1c4d5f3e41  SwiftDtoa.cpp
4016b34b10353bf9da2165aa7060fe703b2c2413e8c53a8d8ea9980958527041  SwiftDtoa.h
SUMS
out=${1:-$here/swiftdtoa-c}
inc=$(mktemp -d)
mkdir -p "$inc/swift/Runtime"
cp "$v/SwiftDtoa.h" "$inc/swift/Runtime/"
${CXX:-g++} -O2 -std=c++17 -I"$inc" -o "$out" "$here/harness.cpp" "$v/SwiftDtoa.cpp"
rm -rf "$inc"
echo "built $out"
