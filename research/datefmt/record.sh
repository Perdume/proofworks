#!/usr/bin/env bash
# Re-run every datefmt oracle over the committed cases and write the outputs.
#
#   research/datefmt/record.sh [DATA_DIR]
#
# DATA_DIR defaults to crates/datefmt/tests/data. Read from it: contexts.tsv,
# patterns-{ldml,strftime}.txt, the sweep set (sweep-contexts.tsv,
# patterns-sweep-{ldml,strftime}.txt) and zones.txt; written to it:
# <dialect>.tsv, sweep-<dialect>.tsv and zonenames.tsv. Needs java +
# javac (21), node + npm (22), python3 (3.13), ruby (3.3), php (8.3), gcc and
# network for the first ICU4J / date-fns download. Every probe runs with
# TZ=UTC so the process zone (which Python's and PHP's %s and flagged
# %z/%Z leak) is fixed.
#
# The D1b dialects (moment, dayjs, Go, PHP date(), PostgreSQL, MySQL, .NET)
# read contexts-ext.tsv and patterns-<family>.txt and also need go (1.24),
# the .NET SDK (8.0) and a Docker daemon (the PostgreSQL and MySQL images of
# scripts/oracle-pins.env). DATEFMT_ORACLES=d1 or d1b records one group only;
# the default records both.
set -euo pipefail
HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
ROOT="$(cd "$HERE/../.." && pwd)"
DATA="$(cd "${1:-$ROOT/crates/datefmt/tests/data}" && pwd)"
BUILD="${DATEFMT_ORACLE_BUILD:-$ROOT/target/datefmt-oracles}"
mkdir -p "$BUILD/java"
export TZ=UTC LC_ALL=C
GROUPS_="${DATEFMT_ORACLES:-all}"
d1() { [ "$GROUPS_" = all ] || [ "$GROUPS_" = d1 ]; }
d1b() { [ "$GROUPS_" = all ] || [ "$GROUPS_" = d1b ]; }
quiet_java() { grep -v '^Picked up' >&2 || true; }

if d1; then
  javac -nowarn -encoding UTF-8 -d "$BUILD/java" "$HERE/oracles/java/JavaOracle.java" "$HERE/oracles/java/JavaZoneNames.java" 2> >(quiet_java)
  OUT="$BUILD/icu" "$HERE/oracles/icu/build.sh"
  ICU_CP="$BUILD/icu/icu4j-78.3.jar:$BUILD/icu"
  DF="$HERE/oracles/datefns"
  if [ ! -d "$DF/node_modules/date-fns" ]; then
    (cd "$DF" && npm ci --ignore-scripts --no-audit --no-fund --loglevel=error)
  fi
  gcc -std=gnu17 -O0 -o "$BUILD/strftime-probe" "$HERE/oracles/strftime/probe.c"

  # record CONTEXTS LDML_PATTERNS STRFTIME_PATTERNS OUTPUT_PREFIX
  record() {
    local C="$1" L="$2" S="$3" O="$4"
    java -cp "$BUILD/java" JavaOracle dtf "$C" "$L" >"${O}java.tsv" 2> >(quiet_java)
    java -cp "$BUILD/java" JavaOracle sdf "$C" "$L" >"${O}java-sdf.tsv" 2> >(quiet_java)
    java -cp "$ICU_CP" IcuOracle "$C" "$L" >"${O}icu.tsv" 2> >(quiet_java)
    node "$DF/probe.js" "$C" "$L" >"${O}date-fns.tsv"
    "$BUILD/strftime-probe" "$C" "$S" >"${O}glibc.tsv"
    python3 -I "$HERE/oracles/strftime/probe.py" "$C" "$S" >"${O}python.tsv"
    ruby "$HERE/oracles/strftime/probe.rb" "$C" "$S" >"${O}ruby.tsv"
    php -n "$HERE/oracles/strftime/probe.php" "$C" "$S" >"${O}php.tsv"
  }
  record "$DATA/contexts.tsv" "$DATA/patterns-ldml.txt" "$DATA/patterns-strftime.txt" "$DATA/"
  record "$DATA/sweep-contexts.tsv" "$DATA/patterns-sweep-ldml.txt" "$DATA/patterns-sweep-strftime.txt" "$DATA/sweep-"

  # Zone names of the built-in zones (src/zonenames.rs is generated from them).
  # Reference zones of ICU metazones get their POSIX rule (the TZif footer of
  # the system tz database) for the partial-location check.
  {
    java -cp "$BUILD/java" JavaZoneNames "$DATA/zones.txt" 2> >(quiet_java)
    java -cp "$ICU_CP" IcuZoneNames "$DATA/zones.txt" 2> >(quiet_java) | tee "$BUILD/icu-zonenames.tsv"
    awk -F'\t' '$4 == "icu golden" {print $5}' "$BUILD/icu-zonenames.tsv" | sort -u | while read -r g; do
      printf '%s\t-\t0\tposix\t%s\n' "$g" "$(tail -n 1 "${TZDIR:-/usr/share/zoneinfo}/$g")"
    done
  } | LC_ALL=C sort -u >"$DATA/zonenames.tsv"

fi

if d1b; then
  JS="$HERE/oracles/moment"
  if [ ! -d "$JS/node_modules/moment" ] || [ ! -d "$JS/node_modules/dayjs" ]; then
    (cd "$JS" && npm ci --ignore-scripts --no-audit --no-fund --loglevel=error)
  fi
  (cd "$HERE/oracles/go" && go build -o "$BUILD/go-probe" probe.go)
  DOTNET_CLI_TELEMETRY_OPTOUT=1 DOTNET_NOLOGO=1 dotnet build "$HERE/oracles/dotnet/Probe.csproj" -c Release \
    -o "$BUILD/dotnet-probe" -v q --nologo >/dev/null
  # record_b FAMILY CONTEXTS PATTERNS OUTPUT_PREFIX
  record_b() {
    local F="$1" C="$2" P="$3" O="$4"
    case "$F" in
      moment)
        node "$JS/probe.js" moment "$C" "$P" >"${O}moment.tsv"
        node "$JS/probe.js" dayjs "$C" "$P" >"${O}dayjs.tsv"
        ;;
      go) "$BUILD/go-probe" "$C" "$P" >"${O}go.tsv" ;;
      php-date) php -n "$HERE/oracles/php-date/probe.php" "$C" "$P" >"${O}php-date.tsv" ;;
      postgres | mysql) python3 -I "$HERE/oracles/sql/probe.py" "$F" "$C" "$P" >"${O}$F.tsv" ;;
      dotnet) dotnet "$BUILD/dotnet-probe/Probe.dll" "$C" "$P" >"${O}dotnet.tsv" ;;
    esac
  }
  for f in moment go php-date postgres mysql dotnet; do
    record_b "$f" "$DATA/contexts-ext.tsv" "$DATA/patterns-$f.txt" "$DATA/"
    record_b "$f" "$DATA/sweep-contexts.tsv" "$DATA/patterns-sweep-$f.txt" "$DATA/sweep-"
  done
  # The zones of the "tzif" contexts, from the tz database the oracles ran
  # with (the corpus test loads them instead of the built-in rules).
  awk -F'\t' '$6 == "tzif" {print $4}' "$DATA/contexts-ext.tsv" | sort -u | while read -r z; do
    mkdir -p "$DATA/tzif/$(dirname "$z")"
    cp "${TZDIR:-/usr/share/zoneinfo}/$z" "$DATA/tzif/$z"
  done
  if [ "${DATEFMT_SQL_KEEP:-1}" = 0 ]; then
    docker rm -f datefmt-oracle-postgres datefmt-oracle-mysql >/dev/null 2>&1 || true
  fi
fi

{
  if d1; then
  echo "java $(java -version 2>&1 | grep -v '^Picked up' | head -1)"
  echo "icu4j 78.3"
  echo "date-fns $(node -p 'require(process.argv[1]).version' "$DF/node_modules/date-fns/package.json")"
  echo "glibc $(getconf GNU_LIBC_VERSION)"
  echo "python $(python3 -c 'import platform; print(platform.python_version())')"
  echo "ruby $(ruby -e 'print RUBY_VERSION')"
  echo "php $(php -n -r 'echo PHP_VERSION;')"
  fi
  if d1b; then
    echo "moment $(node -p 'require(process.argv[1]).version' "$JS/node_modules/moment/package.json")"
    echo "dayjs $(node -p 'require(process.argv[1]).version' "$JS/node_modules/dayjs/package.json")"
    echo "go $(go env GOVERSION)"
    echo "php $(php -n -r 'echo PHP_VERSION;')"
    echo "$(dotnet "$BUILD/dotnet-probe/Probe.dll" --version)"
    echo "postgres $(docker exec datefmt-oracle-postgres postgres --version 2>/dev/null || echo stopped)"
    echo "mysql $(docker exec datefmt-oracle-mysql mysqld --version 2>/dev/null || echo stopped)"
  fi
} >"$BUILD/versions.txt"
d1 && echo "datefmt record: $(wc -l <"$DATA/patterns-ldml.txt") LDML + $(wc -l <"$DATA/patterns-strftime.txt") strftime patterns x $(wc -l <"$DATA/contexts.tsv") contexts; sweep $(wc -l <"$DATA/patterns-sweep-ldml.txt") + $(wc -l <"$DATA/patterns-sweep-strftime.txt") x $(wc -l <"$DATA/sweep-contexts.tsv"); $(wc -l <"$DATA/zonenames.tsv") zone names"
d1b && echo "datefmt record (D1b): moment dayjs go php-date postgres mysql dotnet over $(wc -l <"$DATA/contexts-ext.tsv") contexts + sweep $(wc -l <"$DATA/sweep-contexts.tsv")"
exit 0
