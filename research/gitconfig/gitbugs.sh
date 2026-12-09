#!/bin/bash
# Reproducers for FINDINGS.md §1-2 (git's own section editor vs its parser,
# and the 2.43 --fixed-value crash). Runs in a scratch directory.
set -u
export GIT_CONFIG_NOSYSTEM=1 HOME=/nonexistent LC_ALL=C
d="$(mktemp -d)"; cd "$d"
echo "# $(git --version)"
step() { echo; echo "## $*"; }
run() { echo "\$ $*"; "$@" 2>&1; echo "[exit $?]"; }

step "1a remove-section on a multi-line shell alias breaks the file"
cat > a1 <<'CFG'
[core]
	bare = false
[alias]
	sw = "!f() { \
		[ -z \"$1\" ] && echo usage && return 1; \
		git switch \"$1\"; \
	}; f"
	st = status
[user]
	name = Ada
CFG
run git config -f a1 --list
run git config -f a1 --remove-section alias
run git config -f a1 --list

step "1b continued value starting a line with [ is renamed / deleted"
printf '[a]\n\tx = foo\\\n[b]\n\ty = 1\n' > f2
run git config -f f2 --list
run git config -f f2 --rename-section b c
run git config -f f2 --list
printf '[a]\n\tx = foo\\\n[b]\n\ty = 1\n' > f2
run git config -f f2 --remove-section b
run git config -f f2 --list

step "1c headers the scanner does not see"
printf '[Core]\n\tbare = 1\n' > n4
run git config -f n4 core.bare
run git config -f n4 --remove-section core
printf '\xef\xbb\xbf[core]\n\tbare = true\n' > b1
run git config -f b1 core.bare
run git config -f b1 --remove-section core
printf '[a] [b]\n\tx = 1\n' > b2
run git config -f b2 --list
run git config -f b2 --remove-section b

step "1d a failed remove-section still rewrites the file"
printf '[a]\n\tb = 1 ;x\0yz\n[c]\n\td = 2\n' > n6
run git config -f n6 --list
run git config -f n6 --remove-section zzz
run git config -f n6 --list
run git config -f missing --remove-section a
run ls -la missing

step "2 --fixed-value with a valueless variable (git 2.43: SIGSEGV)"
printf '[a]\n\tb\n' > f3
run git config -f f3 --fixed-value a.b x y
cd / && rm -rf "$d"
