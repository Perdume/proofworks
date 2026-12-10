#!/usr/bin/env bash
# chain.sh START OUTPREFIX V TARGET... : add columns one at a time to START, a
# strength-2 array on V symbols (table file or certificate). Each step is
# `covarr extend -t 2 --add 1 --moves 40000000` followed by the reducer alone
# (examples/postopt_hunt.rs, 4e7 moves, seed 1), keeping the smaller array;
# step j is written to OUTPREFIX_pJ.ca, or OUTPREFIX_pJ_po/CA_*.ca when the
# reducer took rows off. Stops at the first step that is not below its TARGET
# (the best known size for that many columns).
# Build first: cargo build --release -p covarr --bin covarr --example postopt_hunt
set -u
root=$(git -C "$(dirname "$0")" rev-parse --show-toplevel)
bin=$root/target/release/covarr
po=$root/target/release/examples/postopt_hunt
cur=$1; pre=$2; v=$3; shift 3; j=0
for target in "$@"; do
  j=$((j+1)); nxt=${pre}_p$j.ca
  "$bin" extend "$cur" -t 2 --add 1 --moves 40000000 --quiet -o "$nxt" || break
  n=$(grep -m1 '^ca ' "$nxt" | awk '{print $2}'); k=$(grep -m1 '^ca ' "$nxt" | awk '{print $4}')
  d=${pre}_p${j}_po; mkdir -p "$d"
  # postopt_hunt reads space-separated rows; certificates with up to 10 symbols are compact.
  if [ "$v" -le 10 ]; then grep -v '^#' "$nxt" | grep -v '^ca ' | sed 's/./& /g'
  else grep -v '^#' "$nxt" | grep -v '^ca '; fi > "$d/body.txt"
  echo "$d/body.txt 2 $v $n" > "$d/l.txt"
  "$po" "$d/l.txt" "$d" 40000000 1 > "$d/log.tsv"
  r=$(ls "$d"/CA_*.ca 2>/dev/null | head -1)
  [ -n "$r" ] && nxt=$r
  m=$(grep -m1 '^ca ' "$nxt" | awk '{print $2}')
  echo "$(basename "$pre") step $j k=$k extend $n reducer $m target=$target"
  [ "$m" -ge "$target" ] && break
  cur=$nxt
done
