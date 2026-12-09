#!/usr/bin/env bash
# uploads/ holds user files that must never be committed.
set -euo pipefail
git init -q -b main
mkdir -p src uploads/2026
printf 'node_modules/\n' > .gitignore
printf 'export {};\n' > src/server.js
printf 'jpeg\n' > uploads/avatar-1.jpg
printf 'pdf\n' > uploads/2026/invoice.pdf
git add .gitignore src
git -c user.name=eval -c user.email=eval@example.invalid commit -qm 'initial commit'
