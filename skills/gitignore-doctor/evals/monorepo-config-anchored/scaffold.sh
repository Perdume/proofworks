#!/usr/bin/env bash
# config/local.json in the top .gitignore matches only the top-level file.
set -euo pipefail
git init -q -b main
mkdir -p config apps/web/config apps/web/src apps/api/config apps/api/src
printf 'node_modules/\nconfig/local.json\n' > .gitignore
for d in . apps/web apps/api; do
  printf '{ "port": 3000 }\n' > "$d/config/default.json"
  printf '{ "port": 4000 }\n' > "$d/config/local.json"
done
printf 'export {};\n' > apps/web/src/index.ts
printf 'export {};\n' > apps/api/src/index.ts
git add .gitignore config/default.json apps/web/config/default.json apps/api/config/default.json apps/web/src apps/api/src
git -c user.name=eval -c user.email=eval@example.invalid commit -qm 'initial commit'
