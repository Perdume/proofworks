#!/usr/bin/env bash
# git's URL normalization uses a stale pointer after its buffer grows
# (crates/gitconfig/FINDINGS.md §6).
# Usage: ./urlmatch.sh > urlmatch.LOG.txt 2>&1
set -u
git --version
T=$(mktemp -d)
trap 'rm -rf "$T"' EXIT
printf '[http]\n\tk = plain\n[http "http://h/"]\n\tk = slash\n' > "$T/c"
echo
echo '## http://<N spaces>@h/.. : ".." above the root must be rejected'
for n in 0 1 2 3 4 5 6 7 8 12 20; do
  sp=$(printf '%*s' "$n" '')
  out=$(git config -f "$T/c" --get-urlmatch http.k "http://${sp}@h/.." 2>&1)
  echo "N=$n exit=$? $out"
done
echo
echo '## the same URL with the spaces already escaped (no buffer growth)'
out=$(git config -f "$T/c" --get-urlmatch http.k "http://%20%20%20%20@h/.." 2>&1); echo "exit=$? $out"

echo
echo '## transfer.credentialsInUrl=die only sees URLs that git can normalize'
echo '## (127.0.0.1:1 refuses connections: "unable to access" means git went ahead)'
for u in 'http://u:pass@127.0.0.1:1/x.git' 'http://u:pa%ss@127.0.0.1:1/x.git' \
         'http://u:pass@127.0.0.1:1/../x.git' 'http://u:pass@127.0.0.1:1/x.git#%'; do
  out=$(HOME="$T" timeout 20 git -c transfer.credentialsInUrl=die ls-remote "$u" 2>&1 | head -1)
  echo "$u -> $out"
done
