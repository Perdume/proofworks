#!/usr/bin/env bash
# Run the official toml-test runner (same commit as the vendored corpus)
# against the tomlguard binary, pinned to 1.0.0 and to 1.1.0. Needs go and
# network on the first run.
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
root="$(cd "$here/../.." && pwd)"
commit=96fd088448ec0f4d9f061c730ed7854399c46faf
dir="$root/target/toml-test-$commit"
if [ ! -x "$dir/toml-test" ]; then
  rm -rf "$dir.src"
  git clone -q https://github.com/toml-lang/toml-test "$dir.src"
  git -C "$dir.src" checkout -q "$commit"
  mkdir -p "$dir"
  (cd "$dir.src" && go build -o "$dir/toml-test" ./cmd/toml-test)
fi
bin="$root/target/release/tomlguard"
for v in 1.0 1.1; do
  out="$("$dir/toml-test" test -decoder="$bin decode --toml $v" -toml "$v" -color never 2>&1 | tail -3)"
  echo "toml-test $v: $(echo "$out" | tr -s ' \n' ' ')"
  echo "$out" | grep -q 'valid tests: [0-9]* passed, *0 failed' || { echo "$out"; exit 1; }
  echo "$out" | grep -q 'invalid tests: [0-9]* passed, *0 failed' || { echo "$out"; exit 1; }
done
