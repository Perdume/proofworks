#!/usr/bin/env bash
# dist/ is excluded as a directory, so the negation below it is dead.
set -euo pipefail
git init -q -b main
mkdir -p src dist/assets
printf 'node_modules/\ndist/\n!dist/robots.txt\n' > .gitignore
printf 'export const app = 1;\n' > src/index.js
printf 'bundle\n' > dist/bundle.js
printf 'png\n' > dist/assets/logo.png
printf 'User-agent: *\nAllow: /\n' > dist/robots.txt
git add .gitignore src
git -c user.name=eval -c user.email=eval@example.invalid commit -qm 'initial commit'
