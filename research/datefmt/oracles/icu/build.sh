#!/bin/sh
# Fetch ICU4J 78.3 (the ICU release Node 22.23 embeds) from Maven Central,
# check its sha256, and compile the oracle into $OUT (default
# target/datefmt-oracles/icu).
set -eu
HERE=$(cd "$(dirname "$0")" && pwd)
OUT=${OUT:-$HERE/../../../../target/datefmt-oracles/icu}
JAR=icu4j-78.3.jar
SHA=e962c1758d9659ea1e1fbab99c58683f654d304e1126ace19aaabfe39e0edb25
mkdir -p "$OUT"
if [ ! -f "$OUT/$JAR" ]; then
  curl -sSfL --retry 3 -o "$OUT/$JAR.part" "https://repo1.maven.org/maven2/com/ibm/icu/icu4j/78.3/$JAR"
  mv "$OUT/$JAR.part" "$OUT/$JAR"
fi
echo "$SHA  $OUT/$JAR" | sha256sum -c --quiet - || { echo "icu build: $JAR checksum mismatch" >&2; exit 1; }
javac -nowarn -encoding UTF-8 -d "$OUT" -cp "$OUT/$JAR" "$HERE/IcuOracle.java" "$HERE/IcuZoneNames.java" 2>&1 | grep -v '^Picked up' >&2 || true
test -f "$OUT/IcuOracle.class"
