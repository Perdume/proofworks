#!/usr/bin/env bash
# Install the pinned frameworks the probes run against (needs network once:
# PyPI, npm, proxy.golang.org, Maven Central; plus python3, node + npm, go,
# java + javac + mvn, and nginx on PATH or at /usr/sbin/nginx).
#
#   research/corsguard/frameworks/build.sh [OUT]     (default /tmp/corsguard-frameworks)
#
# Pins: python/requirements.txt (pip freeze), node/package-lock.json,
# go/go.sum, spring/pom.xml (Spring Boot parent BOM). nginx is whatever the OS
# package ships; results/nginx.tsv records the version it ran.
set -euo pipefail
HERE="$(cd "$(dirname "$0")" && pwd)"
OUT="${1:-${CORS_FRAMEWORKS_OUT:-/tmp/corsguard-frameworks}}"
mkdir -p "$OUT"
OUT="$(cd "$OUT" && pwd)"

# Python: Starlette, FastAPI, Flask + Flask-CORS, Django + django-cors-headers.
[ -x "$OUT/venv/bin/python" ] || python3 -m venv "$OUT/venv"
PIP_DISABLE_PIP_VERSION_CHECK=1 "$OUT/venv/bin/pip" -q install -r "$HERE/python/requirements.txt"

# Node: Express + cors, installed from the lockfile next to a copy of the probe.
mkdir -p "$OUT/node"
cp "$HERE/node/package.json" "$HERE/node/package-lock.json" "$HERE/node/probe.js" "$OUT/node/"
(cd "$OUT/node" && npm ci -s --no-audit --no-fund --ignore-scripts >/dev/null)

# Go: rs/cors from go.sum.
(cd "$HERE/go" && GOFLAGS=-mod=readonly go build -o "$OUT/go-probe" .)

# Java: Spring Boot classpath from Maven, probe compiled with javac.
(cd "$HERE/spring" && mvn -q -B dependency:build-classpath -Dmdep.outputFile="$OUT/spring-classpath.txt" >/dev/null)
rm -rf "$OUT/spring-classes" && mkdir -p "$OUT/spring-classes"
javac -nowarn -d "$OUT/spring-classes" -cp "$(cat "$OUT/spring-classpath.txt")" "$HERE/spring/Probe.java"

# nginx: only checked here.
command -v nginx >/dev/null || [ -x /usr/sbin/nginx ] || { echo "build.sh: nginx not found (apt-get install nginx-core)"; exit 1; }
echo "build.sh: ready in $OUT"
