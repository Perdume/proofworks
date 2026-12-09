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
set -euo pipefail
HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
ROOT="$(cd "$HERE/../.." && pwd)"
DATA="$(cd "${1:-$ROOT/crates/datefmt/tests/data}" && pwd)"
BUILD="${DATEFMT_ORACLE_BUILD:-$ROOT/target/datefmt-oracles}"
mkdir -p "$BUILD/java"
export TZ=UTC LC_ALL=C
quiet_java() { grep -v '^Picked up' >&2 || true; }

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

{
  echo "java $(java -version 2>&1 | grep -v '^Picked up' | head -1)"
  echo "icu4j 78.3"
  echo "date-fns $(node -p 'require(process.argv[1]).version' "$DF/node_modules/date-fns/package.json")"
  echo "glibc $(getconf GNU_LIBC_VERSION)"
  echo "python $(python3 -c 'import platform; print(platform.python_version())')"
  echo "ruby $(ruby -e 'print RUBY_VERSION')"
  echo "php $(php -n -r 'echo PHP_VERSION;')"
} >"$BUILD/versions.txt"
echo "datefmt record: $(wc -l <"$DATA/patterns-ldml.txt") LDML + $(wc -l <"$DATA/patterns-strftime.txt") strftime patterns x $(wc -l <"$DATA/contexts.tsv") contexts; sweep $(wc -l <"$DATA/patterns-sweep-ldml.txt") + $(wc -l <"$DATA/patterns-sweep-strftime.txt") x $(wc -l <"$DATA/sweep-contexts.tsv"); $(wc -l <"$DATA/zonenames.tsv") zone names"
