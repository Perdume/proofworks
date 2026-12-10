#!/usr/bin/env bash
# Builds every oracle of the protocanon differential into oracles/bin/ and
# their generated code into oracles/*/gen (neither is committed).
#
# Pins (the latest releases on 2026-12-09):
#   protoc / C++ protobuf 36.2 (release tarballs, sha256 below)
#   google.golang.org/protobuf v1.36.12 (go.mod + go.sum)
#   protobuf-java 4.36.2 (Maven Central, sha256 below)
#   Python protobuf 7.36.2 (python/requirements.txt), upb and pure-Python backends
#   @bufbuild/protobuf 2.17.0, protobufjs 8.8.1 + long 5.x (node/package-lock.json)
#   prost 0.14.6 (prost/Cargo.toml, prost/Cargo.lock)
#
# Needs: go, javac/java, python3, node + npm, cargo, cmake + ninja + g++,
# curl and network on the first run. Downloads are cached in $PC_CACHE
# (default: <repo>/target/protocanon-oracles).
set -euo pipefail
HERE="$(cd "$(dirname "$0")" && pwd)"
ROOT="$(cd "$HERE/../../.." && pwd)"
PC_CACHE="${PC_CACHE:-$ROOT/target/protocanon-oracles}"
mkdir -p "$PC_CACHE" "$HERE/bin"
SCHEMA="$HERE/../schema"
PROTOS=(pc3.proto pc2.proto pce.proto)

PB_VERSION=36.2
PROTOC_SHA=121f6c7afe1d4d0e3ea6aab9432038599250134cbf4474cb1167d2c7decd4278
PBSRC_SHA=3d9642a662d10e68ebae5e53f14dcce5105684212d5078f8e0d47d1ab3ae6b64
JAVA_VERSION=4.36.2

fetch() { # url sha256 dest
  if [ ! -f "$3" ]; then curl -fsSL -o "$3.tmp" "$1" && mv "$3.tmp" "$3"; fi
  echo "$2  $3" | sha256sum -c --quiet - || { echo "build.sh: checksum mismatch for $3" >&2; exit 1; }
}

# protoc
fetch "https://github.com/protocolbuffers/protobuf/releases/download/v$PB_VERSION/protoc-$PB_VERSION-linux-x86_64.zip" "$PROTOC_SHA" "$PC_CACHE/protoc.zip"
[ -x "$PC_CACHE/protoc/bin/protoc" ] || (mkdir -p "$PC_CACHE/protoc" && cd "$PC_CACHE/protoc" && unzip -q -o ../protoc.zip)
PROTOC="$PC_CACHE/protoc/bin/protoc"
export PROTOC

# The descriptor set every oracle and the crate tests read.
"$PROTOC" -I"$SCHEMA" --include_imports --descriptor_set_out="$HERE/bin/torture.pb" "${PROTOS[@]}"
cmp -s "$HERE/bin/torture.pb" "$ROOT/crates/protocanon/tests/data/torture.pb" \
  || { echo "build.sh: tests/data/torture.pb is stale; copy oracles/bin/torture.pb over it" >&2; exit 1; }

build_go() {
  GOBIN="$PC_CACHE/bin" go install google.golang.org/protobuf/cmd/protoc-gen-go@v1.36.12
  rm -rf "$HERE/go/gen" && mkdir -p "$HERE/go/gen"
  local m=()
  for p in pc3 pc2 pce; do m+=("--go_opt=M$p.proto=protocanon/oracle/gen/$p"); done
  PATH="$PC_CACHE/bin:$PATH" "$PROTOC" -I"$SCHEMA" --go_out="$HERE/go/gen" --go_opt=paths=import "${m[@]}" "${PROTOS[@]}"
  mv "$HERE/go/gen/protocanon/oracle/gen/"* "$HERE/go/gen/" && rm -rf "$HERE/go/gen/protocanon"
  (cd "$HERE/go" && go build -o "$HERE/bin/oracle-go" .)
}

build_cpp() {
  fetch "https://github.com/protocolbuffers/protobuf/releases/download/v$PB_VERSION/protobuf-$PB_VERSION.tar.gz" "$PBSRC_SHA" "$PC_CACHE/protobuf-src.tar.gz"
  local inst="$PC_CACHE/cpp-install"
  if [ ! -f "$inst/lib/libprotobuf.a" ]; then
    rm -rf "$PC_CACHE/protobuf-$PB_VERSION" "$PC_CACHE/cppbuild"
    tar -xzf "$PC_CACHE/protobuf-src.tar.gz" -C "$PC_CACHE"
    cmake -S "$PC_CACHE/protobuf-$PB_VERSION" -B "$PC_CACHE/cppbuild" -G Ninja -DCMAKE_BUILD_TYPE=Release \
      -Dprotobuf_BUILD_TESTS=OFF -Dprotobuf_BUILD_CONFORMANCE=OFF -Dprotobuf_BUILD_EXAMPLES=OFF \
      -Dprotobuf_FORCE_FETCH_DEPENDENCIES=ON -Dprotobuf_BUILD_PROTOC_BINARIES=OFF -Dprotobuf_BUILD_LIBUPB=OFF \
      -DCMAKE_INSTALL_PREFIX="$inst" > "$PC_CACHE/cmake.log"
    ninja -C "$PC_CACHE/cppbuild" install > "$PC_CACHE/ninja.log"
  fi
  rm -rf "$HERE/cpp/gen" && mkdir -p "$HERE/cpp/gen"
  "$PROTOC" -I"$SCHEMA" --cpp_out="$HERE/cpp/gen" "${PROTOS[@]}"
  local flags
  flags="$(PKG_CONFIG_PATH="$inst/lib/pkgconfig" pkg-config --cflags --libs --static protobuf absl_log_initialize)"
  # shellcheck disable=SC2086
  g++ -O2 -std=c++17 -I"$HERE/cpp/gen" "$HERE/cpp/main.cc" "$HERE"/cpp/gen/*.pb.cc -o "$HERE/bin/oracle-cpp" $flags -lpthread
}

JAVA_SHA=0773e72eaf375e1285df330575bfec5bda5da674d544d0e142a17f89c8f754da
build_java() {
  fetch "https://repo1.maven.org/maven2/com/google/protobuf/protobuf-java/$JAVA_VERSION/protobuf-java-$JAVA_VERSION.jar" "$JAVA_SHA" "$PC_CACHE/protobuf-java.jar"
  rm -rf "$HERE/java/gen" "$HERE/java/classes" && mkdir -p "$HERE/java/gen" "$HERE/java/classes"
  "$PROTOC" -I"$SCHEMA" --java_out="$HERE/java/gen" "${PROTOS[@]}"
  javac -nowarn -encoding UTF-8 -cp "$PC_CACHE/protobuf-java.jar" -d "$HERE/java/classes" $(find "$HERE/java/gen" -name '*.java') "$HERE/java/Main.java" 2>&1 | grep -v _OPTIONS >&2 || true
  cat > "$HERE/bin/oracle-java" <<SH
#!/bin/sh
exec java -Xss64m -cp "$PC_CACHE/protobuf-java.jar:$HERE/java/classes" Main "\$@" 2>/dev/null
SH
  chmod +x "$HERE/bin/oracle-java"
}

build_python() {
  local venv="$PC_CACHE/venv"
  [ -x "$venv/bin/python" ] || python3 -m venv "$venv"
  "$venv/bin/pip" install -q -r "$HERE/python/requirements.txt"
  rm -rf "$HERE/python/gen" && mkdir -p "$HERE/python/gen"
  "$PROTOC" -I"$SCHEMA" --python_out="$HERE/python/gen" "${PROTOS[@]}"
  for impl in upb python; do
    cat > "$HERE/bin/oracle-py-$impl" <<SH
#!/bin/sh
PROTOCOL_BUFFERS_PYTHON_IMPLEMENTATION=$impl exec "$venv/bin/python" -I "$HERE/python/oracle.py" "$HERE/python/gen"
SH
    chmod +x "$HERE/bin/oracle-py-$impl"
  done
}

build_node() {
  (cd "$HERE/node" && npm ci --silent --no-audit --no-fund)
  for m in es pbjs; do
    printf '#!/bin/sh\nexec node "%s/node/oracle.js" %s "%s/bin/torture.pb"\n' "$HERE" "$m" "$HERE" > "$HERE/bin/oracle-$m"
    chmod +x "$HERE/bin/oracle-$m"
  done
}

build_prost() {
  python3 "$HERE/prost/gen_dump.py" "$HERE/bin/torture.pb" > "$HERE/prost/src/dump.rs.new"
  cmp -s "$HERE/prost/src/dump.rs.new" "$HERE/prost/src/dump.rs" || mv "$HERE/prost/src/dump.rs.new" "$HERE/prost/src/dump.rs"
  rm -f "$HERE/prost/src/dump.rs.new"
  (cd "$HERE/prost" && cargo build -q --release --locked)
  cp "$HERE/prost/target/release/protocanon-oracle-prost" "$HERE/bin/oracle-prost"
}

case "${1:-all}" in
  node) build_node ;;
  prost) build_prost ;;
  python) build_python ;;
  java) build_java ;;
  go) build_go ;;
  cpp) build_cpp ;;
  all) build_go; build_cpp; build_java; build_python; build_node; build_prost ;;
esac
echo "oracles built: $(ls "$HERE/bin" | tr '\n' ' ')"
