#!/usr/bin/env bash
# Record buildkit's verdicts for everything `make verify` replays offline.
#
#   record.sh OUTDIR
#
# Writes into OUTDIR (crates/dockerguard/tests/data when refreshing labels):
#   corpus.oracle     NAME<TAB>canonical line (H:hash32 for buildkit/ documents
#                     and lines over 2000 bytes), for every corpus document
#   gen-KIND.fnv      hash32 of buildkit's canonical line for each generated document
#   stages.users      the final image config User from dockerfile2llb (or ERR)
# Needs the oracle (oracle/build.sh) and the release difftool example.
set -euo pipefail
root="$(cd "$(dirname "$0")/../.." && pwd)"
out="$1"
O="$root/research/dockerguard/oracle/bin/oracle"
T="$root/target/release/examples/difftool"
tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT
mkdir -p "$out"

"$T" corpus "$tmp/corpus.frames" "$tmp/corpus.names"
"$O" -frames "$tmp/corpus.frames" > "$tmp/corpus.go" 2>/dev/null
"$T" label-corpus "$tmp/corpus.names" "$tmp/corpus.go" > "$out/corpus.oracle"

for kc in heredoc:10000 mixed:10000 mutate:10000 cont:5000 long:300 stages:5000; do
  kind="${kc%%:*}"; count="${kc##*:}"
  "$T" gen "$kind" 0 "$count" "$tmp/$kind.frames"
  "$O" -frames "$tmp/$kind.frames" > "$tmp/$kind.go" 2>/dev/null
  "$T" hash-lines "$tmp/$kind.go" > "$out/gen-$kind.fnv"
done

"$O" -image-frames "$tmp/stages.frames" 2>/dev/null \
  | sed -E 's/^OK user=(.*) entrypoint=.*/\1/; s/^ERR .*/ERR/; s/^PANIC .*/ERR/' > "$out/stages.users"
wc -l "$out"/* | sed "s|$out/||"
