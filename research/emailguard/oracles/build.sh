#!/usr/bin/env bash
# Build the pinned real email address parsers the emailguard models are checked against,
# and fetch the RFC texts the ABNF reference is extracted from.
# Needs network once (PyPI, npm, Maven Central, rfc-editor.org), plus python3 (3.13), go (1.24),
# node + npm (22), php (8.3), ruby (3.3), java + javac (21), and Playwright's Chromium
# (`require('playwright')` must resolve; set PLAYWRIGHT_BROWSERS_PATH if needed).
#
#   research/emailguard/oracles/build.sh [OUT]     (default /tmp/emailguard-oracles)
set -euo pipefail
HERE="$(cd "$(dirname "$0")" && pwd)"
OUT="${1:-/tmp/emailguard-oracles}"
mkdir -p "$OUT"

JAKARTA_MAIL_API=2.1.5

# Python: stdlib email.utils, email-validator, Django (exact pins, no resolver surprises).
[ -x "$OUT/venv/bin/python" ] || python3 -m venv "$OUT/venv"
"$OUT/venv/bin/pip" -q install --no-deps -r "$HERE/requirements.txt"

# Node: validator.js (package-lock.json pins the exact tarball).
rm -rf "$OUT/node" && mkdir -p "$OUT/node"
cp "$HERE/node/package.json" "$HERE/node/package-lock.json" "$HERE/node/run.js" "$OUT/node/"
(cd "$OUT/node" && npm ci -s --ignore-scripts --no-audit --no-fund >/dev/null)

# Java: Jakarta Mail API (InternetAddress lives in the API jar).
mkdir -p "$OUT/jakarta"
J="$OUT/jakarta/jakarta.mail-api-$JAKARTA_MAIL_API.jar"
[ -f "$J" ] || curl -sSfL -o "$J" "https://repo1.maven.org/maven2/jakarta/mail/jakarta.mail-api/$JAKARTA_MAIL_API/jakarta.mail-api-$JAKARTA_MAIL_API.jar"
javac -nowarn -d "$OUT/jakarta" -cp "$J" "$HERE/jakarta/Oracle.java"

# Go: net/mail of the installed toolchain.
(cd "$HERE/go" && GOFLAGS=-mod=mod go build -o "$OUT/go-oracle" .)

# RFC texts for the ABNF reference (research/emailguard/spec/extract.py).
mkdir -p "$OUT/rfc"
for n in 3629 5234 5321 5322 6531 6532; do
  [ -s "$OUT/rfc/rfc$n.txt" ] || curl -sSfL -o "$OUT/rfc/rfc$n.txt" "https://www.rfc-editor.org/rfc/rfc$n.txt"
done

# Versions (printed into tests/data/oracle-record.tsv by record.py).
{
  echo "python $("$OUT/venv/bin/python" -c 'import sys; print(sys.version.split()[0])')"
  echo "email-validator $("$OUT/venv/bin/python" -c 'import importlib.metadata as m; print(m.version("email-validator"))') (idna $("$OUT/venv/bin/python" -c 'import idna; print(idna.__version__)'))"
  echo "django $("$OUT/venv/bin/python" -c 'import django; print(django.get_version())')"
  echo "go $(go env GOVERSION)"
  echo "validator.js $(node -p "require('$OUT/node/node_modules/validator/package.json').version") (node $(node --version))"
  echo "php $(php -n -r 'echo PHP_VERSION, " (pcre2 ", PCRE_VERSION, ")";')"
  echo "jakarta.mail-api $JAKARTA_MAIL_API (java $(java -version 2>&1 | grep -o 'version "[^"]*"' | head -1 | cut -d'"' -f2))"
  echo "ruby $(ruby -e 'require "uri"; print RUBY_VERSION, " (uri ", URI::VERSION, ")"')"
  echo "chromium $(node -e "require('playwright').chromium.launch().then(async b => { console.log(b.version()); await b.close(); })")"
} > "$OUT/VERSIONS"
cat "$OUT/VERSIONS"
