#!/bin/sh
# Fetch Quartz 2.5.2 (+ slf4j-api) from Maven Central and compile the oracle
# into $OUT (default /tmp/r2/bin). Run with: java -cp "$OUT/quartz/*:$OUT/quartz" QuartzOracle
set -eu
HERE=$(cd "$(dirname "$0")" && pwd)
OUT=${OUT:-/tmp/r2/bin}
J="$OUT/quartz"
mkdir -p "$J"
M=https://repo1.maven.org/maven2
for u in org/quartz-scheduler/quartz/2.5.2/quartz-2.5.2.jar org/slf4j/slf4j-api/2.0.17/slf4j-api-2.0.17.jar; do
  [ -f "$J/$(basename $u)" ] || curl -sSfo "$J/$(basename $u)" "$M/$u"
done
javac -nowarn -d "$J" -cp "$J/quartz-2.5.2.jar" "$HERE/QuartzOracle.java"
cat > "$OUT/quartz_oracle" <<SH
#!/bin/sh
exec java -Xshare:auto -cp "$J/quartz-2.5.2.jar:$J/slf4j-api-2.0.17.jar:$J" QuartzOracle "\$@"
SH
chmod +x "$OUT/quartz_oracle"
echo "built $OUT/quartz_oracle"
