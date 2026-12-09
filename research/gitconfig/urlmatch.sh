#!/usr/bin/env bash
# git's --get-urlmatch ranking: among matching keys the longer host
# pattern wins, so an exact host only outranks a `*` pattern when it is
# longer (crates/gitconfig/FINDINGS.md §6).
# Usage: ./urlmatch.sh > urlmatch.LOG.txt 2>&1
set -u
export GIT_CONFIG_NOSYSTEM=1
git --version
T=$(mktemp -d)
trap 'rm -rf "$T"' EXIT
printf '[http "https://a.example.com"]\n\tk = exact\n[http "https://*.example.com"]\n\tk = wildcard\n' > "$T/c"
printf '[http "https://ab.example.com"]\n\tk = exact\n[http "https://*.example.com"]\n\tk = wildcard\n' > "$T/d"
echo
echo '## exact key first, wildcard key later, same host-pattern length (13 bytes)'
git config -f "$T/c" --get-urlmatch http.k https://a.example.com/
echo '## exact key longer than the wildcard key (14 bytes)'
git config -f "$T/d" --get-urlmatch http.k https://ab.example.com/
