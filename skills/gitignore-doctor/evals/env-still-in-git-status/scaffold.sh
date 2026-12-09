#!/usr/bin/env bash
# A repository where .env was committed first and added to .gitignore later.
set -euo pipefail
commit() { git -c user.name=eval -c user.email=eval@example.invalid commit -qm "$1"; }
git init -q -b main
printf 'node_modules/\n' > .gitignore
printf 'console.log("app");\n' > index.js
printf 'DEBUG=1\n' > .env
git add -A && commit 'initial commit'
printf '.env\n' >> .gitignore
git add .gitignore && commit 'ignore .env'
printf 'API_KEY=dev-only\n' >> .env
