#!/usr/bin/env bash
# run_claims.sh CLAIMS_FILE BUDGET TIMEOUT LOG  -- prove each claim line, certificates in certs/
set -u
cd "$(dirname "$0")"
while read -r line; do
  [ -z "$line" ] && continue
  case "$line" in \#*) continue;; esac
  name=$(echo "$line" | sed 's/ /_/g; s/>/-/g; s/,/./g')
  timeout $(( $2 + 120 )) python3 prove.py $line --budget "$2" --timeout "$3" --out "certs/$name.cert" --log "$4"
done < "$1"
