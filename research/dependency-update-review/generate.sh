#!/usr/bin/env bash
# Regenerate the lockfiles of skills/dependency-update-review/fixtures/lockfiles/
# (the stand-in pull requests its examples and evals review):
#
#   research/dependency-update-review/generate.sh [OUT_DIR]
#
# OUT_DIR defaults to the skill's fixtures/lockfiles. Every lockfile is written
# by npm 12.2.3 (`npm install --package-lock-only --ignore-scripts`), except the
# two edits tamper.py makes to the dotenv pull request, which are what a
# malicious commit would change. Each step resolves versions as the registry
# stood on a fixed date (npm --before), so a rerun picks the same versions
# unless one is unpublished; the committed files are the fixtures, this script
# records how they were made. Needs network access to registry.npmjs.org.
#
#   express-4        orders-api on express ^4.22.3, dotenv locked at 16.4.7
#   express-5        Dependabot "Bump express from 4.22.3 to 5.3.0" on top of it
#   dotenv-16.6.1    "Bump dotenv from 16.4.7 to 16.6.1" (lockfile-only) on top
#                    of express-5, then tampered: ms@2.1.3 gets another tarball's
#                    integrity, debug@4.4.3 is fetched from
#                    https://registry.npmjs.org@evil.example/...
#   es5-ext-0.10.53  a project pinning es5-ext 0.10.53, locked in May 2020
#   es5-ext-0.10.62  Renovate "Update dependency es5-ext to v0.10.62" (August
#                    2022): the 0.10.54+ releases run a postinstall script, and
#                    npm records it ("hasInstallScript": true; real metadata)
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
out="${1:-$here/../../skills/dependency-update-review/fixtures/lockfiles}"
mkdir -p "$out"
out="$(cd "$out" && pwd)"
npm_() { npx --yes npm@12.2.3 "$@" --package-lock-only --ignore-scripts --no-audit --no-fund --loglevel=error; }
work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT

# express-4: lock dotenv at 16.4.7 first, then widen the range (npm keeps the lock)
mkdir "$work/express-4" && cd "$work/express-4"
cat > package.json <<'JSON'
{
  "name": "orders-api",
  "version": "1.4.0",
  "private": true,
  "main": "src/server.js",
  "engines": {
    "node": ">=18"
  },
  "dependencies": {
    "dotenv": "16.4.7",
    "express": "^4.22.3"
  }
}
JSON
npm_ install --before 2026-12-08
sed -i 's/"dotenv": "16.4.7"/"dotenv": "^16.4.7"/' package.json
npm_ install --before 2026-12-08

cp -R "$work/express-4" "$work/express-5" && cd "$work/express-5"
npm_ install --before 2026-12-08 --save express@^5.3.0

cp -R "$work/express-5" "$work/dotenv-16.6.1" && cd "$work/dotenv-16.6.1"
npm_ update --before 2026-12-08 dotenv
python3 -I "$here/tamper.py" package-lock.json

mkdir "$work/es5-ext-0.10.53" && cd "$work/es5-ext-0.10.53"
cat > package.json <<'JSON'
{
  "name": "legacy-build",
  "version": "2.0.0",
  "private": true,
  "dependencies": {
    "es5-ext": "0.10.53"
  }
}
JSON
npm_ install --before 2020-06-01
cp -R "$work/es5-ext-0.10.53" "$work/es5-ext-0.10.62" && cd "$work/es5-ext-0.10.62"
npm_ install --before 2022-09-01 --save --save-exact es5-ext@0.10.62

for d in express-4 express-5 dotenv-16.6.1 es5-ext-0.10.53 es5-ext-0.10.62; do
  mkdir -p "$out/$d"
  cp "$work/$d/package.json" "$work/$d/package-lock.json" "$out/$d/"
  echo "$d: $(grep -c '"node_modules/' "$out/$d/package-lock.json") packages"
done
