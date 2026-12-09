#!/usr/bin/env bash
# Build / install every multiguard oracle (needs go, cargo, npm, pip, gem, php; network once).
# Everything lands in $MG_ORACLES (default /tmp/mg-oracles), except node_modules.
set -euo pipefail
cd "$(dirname "$0")"
O="${MG_ORACLES:-/tmp/mg-oracles}"
mkdir -p "$O/bin"
(cd go && go build -o "$O/bin/go-oracle" .)
(cd rust && cargo build --release -q && cp target/release/mg-oracle-multer "$O/bin/")
(cd node && npm install --silent --no-audit --no-fund)
[ -x "$O/py/bin/python3" ] || python3 -m venv "$O/py"
"$O/py/bin/pip" install -q -r python/requirements.txt
gem list -i rack -v 3.2.9 --install-dir "$O/gems" >/dev/null 2>&1 \
  || gem install -q --no-document --install-dir "$O/gems" rack -v 3.2.9
echo "go $(go env GOVERSION), node $(node --version) (undici $(node -p process.versions.undici)), $(php -r 'echo "php ".PHP_VERSION;'), ruby $(ruby -e 'print RUBY_VERSION'), $("$O/py/bin/python3" --version)"
echo "oracles ready in $O"
