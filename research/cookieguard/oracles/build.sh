#!/usr/bin/env bash
# Build the pinned real cookie parsers the models are checked against.
# Needs network once (PyPI, npm, RubyGems, Maven Central, crates.io), plus
# go, python3, node + npm, ruby + gem, java + javac, php, cargo.
#
#   research/cookieguard/oracles/build.sh [OUT]     (default /tmp/cookieguard-oracles)
set -euo pipefail
HERE="$(cd "$(dirname "$0")" && pwd)"
OUT="${1:-/tmp/cookieguard-oracles}"
mkdir -p "$OUT"

TOMCAT=11.0.30
DJANGO=6.1.4
WERKZEUG=3.1.9
RACK=3.2.9

# Python: stdlib http.cookies, Django, Werkzeug.
[ -x "$OUT/venv/bin/python" ] || python3 -m venv "$OUT/venv"
"$OUT/venv/bin/pip" -q install "django==$DJANGO" "werkzeug==$WERKZEUG"

# Node: cookie 0.7.2 (Express via cookie-parser) and 2.0.2.
rm -rf "$OUT/node" && cp -r "$HERE/node" "$OUT/node"
(cd "$OUT/node" && npm install -s --no-audit --no-fund >/dev/null)

# Ruby: Rack.
gem install --install-dir "$OUT/gems" rack -v "$RACK" --no-document >/dev/null

# Java: Tomcat.
mkdir -p "$OUT/tomcat"
J="$OUT/tomcat/tomcat-embed-core-$TOMCAT.jar"
[ -f "$J" ] || curl -sSfL -o "$J" "https://repo1.maven.org/maven2/org/apache/tomcat/embed/tomcat-embed-core/$TOMCAT/tomcat-embed-core-$TOMCAT.jar"
javac -nowarn -d "$OUT/tomcat" -cp "$J" "$HERE/tomcat/Oracle.java"

# Go: net/http of the installed toolchain.
(cd "$HERE/go" && go build -o "$OUT/go-oracle" .)

# Rust: cookie 0.18.1.
cargo build -q --release --manifest-path "$HERE/rustcookie/Cargo.toml" --target-dir "$OUT/rust-target"

# Versions.
{
  echo "go $(go env GOVERSION)"
  echo "python $("$OUT/venv/bin/python" -c 'import sys; print(sys.version.split()[0])')"
  echo "django $DJANGO"
  echo "werkzeug $WERKZEUG"
  echo "node $(node --version)"
  echo "cookie(npm) 0.7.2 2.0.2"
  echo "rack $RACK (ruby $(ruby -e 'print RUBY_VERSION'))"
  echo "tomcat $TOMCAT (java $(java -version 2>&1 | grep -o 'version "[^"]*"' | head -1))"
  echo "php $(php -r 'echo PHP_VERSION;')"
  echo "cookie(crate) 0.18.1"
} > "$OUT/VERSIONS"
cat "$OUT/VERSIONS"
