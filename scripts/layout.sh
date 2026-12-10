#!/usr/bin/env bash
# Repository layout rule (candidates/README.md): candidate reports
# (CANDIDATES*.md) live only in candidates/. Any other copy, tracked or not,
# fails, so a report written at the root is caught before it is merged.
set -euo pipefail
root="$(cd "$(dirname "$0")/.." && pwd)"
cd "$root"
# .claude/ holds local agent worktrees (whole checkouts with their own candidates/).
stray="$(find . \( -path ./.git -o -path ./target -o -path ./candidates -o -path ./.claude \) -prune \
  -o -name 'CANDIDATES*.md' -print | sed 's|^\./||' | sort)"
if [ -n "$stray" ]; then
  echo "layout: candidate reports belong in candidates/ (candidates/README.md). Move them with:" >&2
  printf '%s\n' "$stray" | while IFS= read -r f; do
    printf '  git mv %s candidates/\n' "$f" >&2
  done
  exit 1
fi
count="$(find candidates -maxdepth 1 -name 'CANDIDATES*.md' | wc -l | tr -d ' ')"
echo "layout: $count candidate reports, all in candidates/"
