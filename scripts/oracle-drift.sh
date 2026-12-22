#!/usr/bin/env bash
# oracle-drift: re-derive a crate's oracle corpus and fail if it differs from
# the committed one.
#
#   scripts/oracle-drift.sh <crate>     check one crate
#   scripts/oracle-drift.sh --list      crates that have an oracle-drift check
#
# How it works: the generator inputs (research/<round>/...) are copied into a
# scratch directory that mirrors the repository layout, the pinned oracle
# (CPython / Go / Node stdlib, an npm / Go / PyPI package, or an official test
# suite at a pinned commit) is run there, and every file it produces is
# compared byte for byte with the committed copy. Tracked files are never
# written.
#
# Exit status (and the last line of output):
#   0  VERIFIED    every re-derived file is identical to the committed one
#   1  DRIFT       a re-derived file differs, is missing, or a generator failed
#   2  UNVERIFIED  the oracle could not be run here (tool missing, wrong
#                  interpreter version, no network); nothing was checked
#
# Environment:
#   ORACLE_DRIFT_ANY_VERSION=1  run even if python/go/node differ from
#                               scripts/oracle-pins.env (reported as unpinned)
#   ORACLE_DRIFT_UPSTREAM=1     fetch official suites from the default branch
#                               instead of the pinned commit
#   ORACLE_DRIFT_KEEP=1         keep the scratch directory for inspection
#   ORACLE_DRIFT_CACHE=dir      npm / pip / Go build cache and downloads
#                               (default: target/oracle-cache)
#   ORACLE_CHROMIUM_PATH=file   the Chromium that the browser oracles run
#                               (default: the pinned build, downloaded)
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
# shellcheck source=oracle-pins.env
. "$ROOT/scripts/oracle-pins.env"

CRATES=(
  base32 base85 cbor checkdigit checksum codeowners composespec corsguard cspguard datefmt ecfg floatparse fnv ghaflow globdiff
  hexguard httpcache httpdate
  imgref ipcanon jcs jsonguard jsonpatch lockdiff maildate mimeword numguard pathguard pctguard
  punycode purl qprint qsguard robotsguard semverreq sfield shlex spdx textmeasure uriref
  uritemplate uucode verdiff unorm wheeltags yamlguard
)

if [ "${1:-}" = "--list" ]; then
  printf '%s\n' "${CRATES[@]}"
  exit 0
fi
crate="${1:?usage: oracle-drift.sh <crate> | --list}"
case " ${CRATES[*]} " in
  *" $crate "*) ;;
  *) echo "oracle-drift: no oracle-drift check for '$crate' (see --list)" >&2; exit 2 ;;
esac

CACHE="${ORACLE_DRIFT_CACHE:-$ROOT/target/oracle-cache}"
mkdir -p "$CACHE"
CACHE="$(cd "$CACHE" && pwd)"
TMP="$(mktemp -d "${TMPDIR:-/tmp}/oracle-drift-$crate.XXXXXX")"
if [ "${ORACLE_DRIFT_KEEP:-0}" = 1 ]; then
  trap 'st=$?; echo "oracle-drift $crate: scratch kept at $TMP"; exit $st' EXIT
else
  trap 'st=$?; rm -rf "$TMP" || true; exit $st' EXIT
fi

# Keep toolchains from reaching outside the pins or the scratch directory.
export GOTOOLCHAIN=local GOFLAGS=-mod=readonly GOCACHE="${GOCACHE:-$CACHE/go-build}"
export npm_config_cache="$CACHE/npm" npm_config_update_notifier=false
export PIP_DISABLE_PIP_VERSION_CHECK=1 PYTHONDONTWRITEBYTECODE=1

say() { echo "oracle-drift $crate: $*"; }
unverified() {
  say "$*"
  say "UNVERIFIED (the oracle was not run; nothing was compared)"
  exit 2
}

UNPINNED=()
pin_check() { # tool have want
  local have_mm
  have_mm="$(printf '%s' "$2" | sed -E 's/^v?([0-9]+)(\.([0-9]+))?.*/\1.\3/; s/\.$//')"
  case "$have_mm" in
    "$3" | "$3".*) return 0 ;;
  esac
  if [ "${ORACLE_DRIFT_ANY_VERSION:-0}" = 1 ]; then
    UNPINNED+=("$1 $2 (pinned $3)")
  else
    unverified "$1 $2 is not the pinned $3 (scripts/oracle-pins.env; ORACLE_DRIFT_ANY_VERSION=1 to run anyway)"
  fi
}

ORACLES=()
need_python() {
  command -v python3 >/dev/null || unverified "python3 not found (pinned CPython $ORACLE_PYTHON)"
  local v
  v="$(python3 -c 'import platform; print(platform.python_version())')"
  pin_check python "$v" "$ORACLE_PYTHON"
  ORACLES+=("CPython $v")
}
need_go() {
  command -v go >/dev/null || unverified "go not found (pinned Go $ORACLE_GO)"
  local v
  v="$(go env GOVERSION)"
  v="${v#go}"
  pin_check go "$v" "$ORACLE_GO"
  ORACLES+=("Go $v")
}
need_node() {
  command -v node >/dev/null || unverified "node not found (pinned Node $ORACLE_NODE)"
  local v
  v="$(node --version)"
  v="${v#v}"
  local major="${v%%.*}"
  if [ "$major" != "$ORACLE_NODE" ]; then
    if [ "${ORACLE_DRIFT_ANY_VERSION:-0}" = 1 ]; then
      UNPINNED+=("node $v (pinned $ORACLE_NODE)")
    else
      unverified "node $v is not the pinned $ORACLE_NODE.x (scripts/oracle-pins.env; ORACLE_DRIFT_ANY_VERSION=1 to run anyway)"
    fi
  fi
  ORACLES+=("Node $v")
}
# rustc runs std::path probes. Not pinned: Path::join / components on Unix
# have not changed since Rust 1.0; the version is recorded in the report.
need_rustc() {
  command -v rustc >/dev/null || unverified "rustc not found (needed for the std::path probes)"
  ORACLES+=("$(rustc --version | cut -d' ' -f1-2)")
}
need_npm() {
  need_node
  command -v npm >/dev/null || unverified "npm not found (needed for npm ci of the pinned oracle packages)"
}
need_cc() {
  command -v gcc >/dev/null || unverified "gcc not found (the C library oracle is built with gcc)"
  local libc
  libc="$(getconf GNU_LIBC_VERSION 2>/dev/null || echo 'libc unknown')"
  ORACLES+=("gcc $(gcc -dumpversion) -std=$ORACLE_CSTD / $libc")
}
need_java() {
  local v="" home="JAVA_HOME_${ORACLE_JAVA}_X64"
  javac_version() { javac -version 2>&1 | grep -v '^Picked up' | awk '{print $2}'; }
  if command -v java >/dev/null && command -v javac >/dev/null; then v="$(javac_version)"; fi
  case "$v" in
    "$ORACLE_JAVA" | "$ORACLE_JAVA".*) ;;
    *)
      # GitHub's runner image carries several JDKs and names each this way.
      if [ -n "${!home:-}" ] && [ -x "${!home}/bin/javac" ]; then
        export JAVA_HOME="${!home}" PATH="${!home}/bin:$PATH"
        v="$(javac_version)"
      fi
      ;;
  esac
  [ -n "$v" ] || unverified "java/javac not found (pinned JDK $ORACLE_JAVA)"
  pin_check java "$v" "$ORACLE_JAVA"
  ORACLES+=("JDK $v")
}
need_ruby() {
  command -v ruby >/dev/null || unverified "ruby not found (pinned Ruby $ORACLE_RUBY)"
  local v
  v="$(ruby -e 'print RUBY_VERSION')"
  pin_check ruby "$v" "$ORACLE_RUBY"
  ORACLES+=("Ruby $v")
}
need_php() {
  command -v php >/dev/null || unverified "php not found (pinned PHP $ORACLE_PHP)"
  local v
  v="$(php -n -r 'echo PHP_VERSION;')"
  pin_check php "$v" "$ORACLE_PHP"
  ORACLES+=("PHP $v")
}
need_dotnet() {
  command -v dotnet >/dev/null || unverified "dotnet not found (pinned .NET SDK $ORACLE_DOTNET)"
  local v
  # dotnet takes the newest SDK installed unless a global.json above the working
  # directory asks for a line.
  if [ -n "$(dotnet --list-sdks | grep "^$ORACLE_DOTNET\.")" ]; then
    printf '{"sdk":{"version":"%s.100","rollForward":"latestFeature"}}\n' "$ORACLE_DOTNET" >"$TMP/global.json"
  fi
  v="$(cd "$TMP" && dotnet --version 2>/dev/null)"
  pin_check dotnet "$v" "$ORACLE_DOTNET"
  ORACLES+=(".NET SDK $v")
}
need_docker() { # image...
  command -v docker >/dev/null && docker info >/dev/null 2>&1 || unverified "no Docker daemon (needed for the pinned images $*)"
  ORACLES+=("$@")
}
need_net() { # host...
  command -v curl >/dev/null || unverified "curl not found"
  local h
  for h in "$@"; do
    curl -sS -o /dev/null --max-time 20 "https://$h/" 2>/dev/null \
      || unverified "cannot reach https://$h/ (network needed to fetch the pinned oracle)"
  done
}

# stage PATH...: copy repository paths into the scratch tree (never node_modules).
stage() {
  local p
  for p in "$@"; do
    [ -e "$ROOT/$p" ] || { say "staging: $p does not exist"; say "DRIFT"; exit 1; }
    mkdir -p "$TMP/$(dirname "$p")"
    if [ -d "$ROOT/$p" ]; then
      mkdir -p "$TMP/$p"
      (cd "$ROOT/$p" && tar --exclude=node_modules --exclude=__pycache__ -cf - .) | (cd "$TMP/$p" && tar -xf -)
    else
      cp -p "$ROOT/$p" "$TMP/$p"
    fi
  done
}

# expect PATH...: files the oracle must re-derive. They are removed from the
# scratch tree first, so a generator that silently skips a file is caught.
EXPECT=()
expect() {
  local p
  for p in "$@"; do
    EXPECT+=("$p")
    rm -f "$TMP/$p"
    mkdir -p "$TMP/$(dirname "$p")"
  done
}

# run DIR CMD...: run a generator step inside the scratch tree.
STEP=0
run() {
  local dir="$1"
  shift
  STEP=$((STEP + 1))
  local log="$TMP/.step$STEP.log"
  if ! (cd "$TMP/$dir" && "$@") >"$log" 2>&1; then
    say "generator step failed in $dir: $*"
    tail -n 30 "$log" | sed 's/^/    /'
    say "DRIFT (the oracle run itself failed)"
    exit 1
  fi
}
# runsh DIR 'shell command': same, for steps that redirect output.
runsh() {
  local dir="$1"
  run "$dir" bash -c "set -euo pipefail; $2"
}

# npm_ci DIR: install exactly the package-lock.json versions (no scripts).
npm_ci() {
  local dir="$1"
  [ -f "$ROOT/$dir/package-lock.json" ] || { say "$dir has no package-lock.json; npm oracle is not pinned"; say "DRIFT"; exit 1; }
  run "$dir" npm ci --ignore-scripts --no-audit --no-fund --loglevel=error
  ORACLES+=("$(cd "$TMP/$dir" && node -e '
    const l = require("./package-lock.json");
    const d = Object.keys((l.packages[""] || {}).dependencies || {});
    console.log(d.map(n => n + "@" + l.packages["node_modules/" + n].version).join(" "));')")
}

# need_chromium DIR [shell]: the pinned Chromium (ORACLE_CHROMIUM), driven by
# the Playwright that npm_ci installed in DIR. The probes launch the program
# that ORACLE_CHROMIUM_PATH names: the caller's, or else the Chrome for Testing
# build downloaded here (`shell`: its headless shell).
need_chromium() {
  local dir="$1" exe=chrome sha="$ORACLE_CHROMIUM_SHA256" name new v
  if [ "${2:-}" = shell ]; then
    exe=chrome-headless-shell sha="$ORACLE_CHROMIUM_SHELL_SHA256"
  fi
  if [ -z "${ORACLE_CHROMIUM_PATH:-}" ]; then
    [ "$(uname -sm)" = "Linux x86_64" ] \
      || unverified "the pinned Chromium is a Linux x86_64 build (ORACLE_CHROMIUM_PATH names another $ORACLE_CHROMIUM)"
    name="$exe-linux64"
    if [ ! -x "$CACHE/$exe-$ORACLE_CHROMIUM/$exe" ]; then
      command -v unzip >/dev/null || unverified "unzip not found (needed for the pinned Chromium)"
      need_net storage.googleapis.com
      curl -fsSL --retry 3 -o "$TMP/$name.zip" \
        "https://storage.googleapis.com/chrome-for-testing-public/$ORACLE_CHROMIUM/linux64/$name.zip" \
        || unverified "could not download Chromium $ORACLE_CHROMIUM ($name.zip)"
      echo "$sha  $TMP/$name.zip" | sha256sum -c --status \
        || unverified "$name.zip is not the pinned build (sha256 in scripts/oracle-pins.env)"
      # Unpacked beside its final place, so the cache never holds half a browser.
      new="$(mktemp -d "$CACHE/$exe.XXXXXX")"
      unzip -q "$TMP/$name.zip" -d "$new" && mv -T "$new/$name" "$CACHE/$exe-$ORACLE_CHROMIUM" && rmdir "$new" \
        || unverified "could not unpack $name.zip into $CACHE"
    fi
    export ORACLE_CHROMIUM_PATH="$CACHE/$exe-$ORACLE_CHROMIUM/$exe"
  fi
  chromium_version() {
    (cd "$TMP/$dir" && node -e '
      require("playwright").chromium.launch({ executablePath: process.env.ORACLE_CHROMIUM_PATH })
        .then(async (b) => { console.log(b.version()); await b.close(); });') 2>"$TMP/.chromium.log"
  }
  if ! v="$(chromium_version)"; then
    # Most likely missing system libraries; Playwright knows their packages.
    (cd "$TMP/$dir" && node node_modules/playwright/cli.js install-deps chromium) >"$TMP/.deps.log" 2>&1 || true
    v="$(chromium_version)" \
      || { tail -5 "$TMP/.chromium.log"; unverified "Chromium does not start here (missing system libraries? npx playwright install-deps chromium)"; }
  fi
  if [ "$v" != "$ORACLE_CHROMIUM" ]; then
    if [ "${ORACLE_DRIFT_ANY_VERSION:-0}" = 1 ]; then
      UNPINNED+=("chromium $v (pinned $ORACLE_CHROMIUM)")
    else
      unverified "Chromium $v is not the pinned $ORACLE_CHROMIUM (scripts/oracle-pins.env; ORACLE_DRIFT_ANY_VERSION=1 to run anyway)"
    fi
  fi
  ORACLES+=("Chromium $v")
}

# py_venv REQFILE: a cached venv with exactly the pinned PyPI oracle packages,
# first on PATH so `python3 -I gen.py` uses it.
py_venv() {
  local req="$ROOT/$1" key venv
  key="$( (python3 -c 'import sys; print(sys.version)'; cat "$req") | sha256sum | cut -c1-16)"
  venv="$CACHE/venv-$key"
  if [ ! -x "$venv/bin/python3" ]; then
    rm -rf "$venv"
    python3 -m venv "$venv" >/dev/null 2>&1 || unverified "python3 -m venv failed (needed to install $1)"
    "$venv/bin/python3" -m pip install -q --no-deps --only-binary=:all: -r "$req" >"$TMP/.pip.log" 2>&1 \
      || { rm -rf "$venv"; tail -5 "$TMP/.pip.log"; unverified "pip install -r $1 failed (network?)"; }
  fi
  export PATH="$venv/bin:$PATH"
  ORACLES+=("$(grep -E '^[A-Za-z0-9_.-]+==' "$req" | tr '\n' ' ')")
}

# suite VAR DEST FILE...: fetch FILEs of the official suite pinned in VAR
# (owner/repo@sha) into DEST (relative to the scratch root). Each fetched file
# must equal the vendored copy under the same path.
suite() {
  local var="$1" dest="$2"
  shift 2
  local spec="${!var}" repo ref f url
  repo="${spec%@*}"
  ref="${spec#*@}"
  [ "${ORACLE_DRIFT_UPSTREAM:-0}" = 1 ] && ref=HEAD
  need_net raw.githubusercontent.com
  for f in "$@"; do
    local src="${f%%:*}" out="${f#*:}"
    url="https://raw.githubusercontent.com/$repo/$ref/$src"
    mkdir -p "$TMP/$dest/$(dirname "$out")"
    curl -fsSL --retry 3 --max-time 60 "$url" -o "$TMP/$dest/$out" \
      || { say "fetch failed: $url"; say "DRIFT (pinned suite file not retrievable)"; exit 1; }
    EXPECT+=("$dest/$out")
  done
  ORACLES+=("$repo@${ref:0:12}")
}

# git_fixture VAR DEST: check out the fixture repo pinned in VAR (owner/repo@sha)
# into DEST (generator input only; there is no vendored copy to compare).
git_fixture() {
  local var="$1" dest="$2"
  local spec="${!var}" repo sha
  repo="${spec%@*}"
  sha="${spec#*@}"
  [ "${ORACLE_DRIFT_UPSTREAM:-0}" = 1 ] && sha=HEAD
  need_net github.com
  rm -rf "${TMP:?}/$dest"
  git init -q "$TMP/$dest"
  git -C "$TMP/$dest" fetch -q --depth 1 "https://github.com/$repo" "$sha" 2>"$TMP/.git.log" \
    || { cat "$TMP/.git.log"; say "fetch failed: github.com/$repo@$sha"; say "DRIFT (pinned fixture not retrievable)"; exit 1; }
  git -C "$TMP/$dest" -c advice.detachedHead=false checkout -q FETCH_HEAD
  ORACLES+=("$repo@$(git -C "$TMP/$dest" rev-parse --short=12 HEAD)")
}

# gomod DIR: name the pinned Go module oracles (from DIR/go.mod) in the report.
gomod() {
  ORACLES+=("$(awk '/^require \(/{b=1;next} b&&/^\)/{b=0} /^require [^(]/{print $2"@"$3} b{print $1"@"$2}' "$ROOT/$1/go.mod" | tr '\n' ' ')")
}

# need_go_toolchain VERSION: run Go probes on exactly goVERSION, which the go
# command downloads from proxy.golang.org (for module oracles that need a newer
# Go than the stdlib pin).
need_go_toolchain() {
  command -v go >/dev/null || unverified "go not found (needed to fetch the pinned go$1 toolchain)"
  need_net proxy.golang.org
  export GOTOOLCHAIN="go$1"
  local v
  v="$(go env GOVERSION 2>/dev/null)" || unverified "could not obtain the pinned toolchain go$1"
  [ "$v" = "go$1" ] || unverified "toolchain is $v, expected go$1"
  ORACLES+=("Go $1 (pinned toolchain)")
}

# ---------------------------------------------------------------------------
# Per-crate recipes. Each stages generator inputs, declares the files the
# oracle must re-derive (expect), then runs the pinned oracle.
# ---------------------------------------------------------------------------

# CPython stdlib oracle, one gen.py writing one corpus file.
py_stdlib() { # research-dir output...
  local dir="$1"
  shift
  need_python
  stage "$dir"
  expect "$@"
  run "$dir" python3 -I gen.py
}

# Recorded multi-runtime probes (rounds 19-22): every reference parser
# re-runs over cases.txt, then gen.py derives tests/oracle.rs from the outputs.
probes() { # research-dir crate [c]
  local dir="$1" crate_="$2" with_c="${3:-}"
  need_python
  need_go
  need_node
  if [ "$with_c" = c ]; then need_cc; fi
  stage "$dir"
  expect "$dir/o_go.txt" "$dir/o_py.txt" "$dir/o_node.txt" "crates/$crate_/tests/oracle.rs"
  if [ "$with_c" = c ]; then expect "$dir/o_c.txt"; fi
  runsh "$dir" 'go run gp.go > o_go.txt'
  run "$dir" python3 -I py_probe.py
  run "$dir" node node_probe.js
  if [ "$with_c" = c ]; then runsh "$dir" "gcc -std=$ORACLE_CSTD -O0 -o cprobe cp.c && ./cprobe > o_c.txt"; fi
  run "$dir" python3 -I gen.py
}

# Go stdlib emits cases.tsv, gen.py turns it into Rust.
go_then_py() { # research-dir output
  need_go
  need_python
  stage "$1"
  expect "$2"
  runsh "$1" 'go run gen.go > cases.tsv'
  run "$1" python3 -I gen.py
}

recipe() {
  case "$crate" in
  base32) py_stdlib research/round37/base32 crates/base32/tests/corpus.rs ;;
  base85 | maildate)
    # CPython is the gate oracle; Go (encoding/ascii85, net/mail) is a second
    # implementation that must agree wherever it also accepts (xcheck.py).
    local dir=research/round45/base85 tsv=go_enc.tsv
    [ "$crate" = maildate ] && dir=research/round44/maildate tsv=go_out.tsv
    need_go
    py_stdlib "$dir" "crates/$crate/tests/corpus.rs"
    runsh "$dir" "go run gen.go > $tsv"
    run "$dir" python3 -I xcheck.py
    say "$(grep -h '^go-crosscheck:' "$TMP"/.step*.log | head -1)"
    ;;
  mimeword) py_stdlib research/round47/mimeword crates/mimeword/tests/corpus.rs ;;
  punycode) py_stdlib research/round38/punycode crates/punycode/tests/corpus.rs ;;
  shlex) py_stdlib research/round50/shlex crates/shlex/tests/corpus.rs ;;
  uucode) py_stdlib research/round48/uucode crates/uucode/tests/corpus.rs ;;
  qprint) py_stdlib research/round46/qprint crates/qprint/tests/corpus.rs ;;
  ipcanon)
    py_stdlib research/round39/ipcanon crates/ipcanon/tests/corpus.rs
    stage research/round40/ipprefix
    expect crates/ipcanon/tests/prefix_corpus.rs
    run research/round40/ipprefix python3 -I gen.py
    ;;

  fnv)
    need_go
    stage research/round49/fnv
    expect crates/fnv/tests/corpus.rs
    run research/round49/fnv go run gen.go
    ;;
  httpdate) go_then_py research/round42/httpdate crates/httpdate/tests/corpus.rs ;;
  checksum) go_then_py research/round43/checksum crates/checksum/tests/corpus.rs ;;
  checkdigit)
    # python-stdnum 2.2 (research/checkdigit/oracle/requirements.txt) and the formulas in gen.py
    # re-derive the validation corpus and every profile count (Python brute force + pair-state program).
    need_python
    need_net pypi.org files.pythonhosted.org
    stage research/checkdigit
    py_venv research/checkdigit/oracle/requirements.txt
    expect crates/checkdigit/tests/data/oracle.tsv crates/checkdigit/tests/data/profiles.tsv
    run research/checkdigit/oracle python3 -I gen.py
    ;;
  uriref)
    go_then_py research/round41/uriref crates/uriref/tests/corpus.rs
    # The python / go join models: CPython urljoin and Go ResolveReference
    # on the same pairs (research/uriref/join).
    stage research/uriref/join
    expect crates/uriref/tests/join_corpus.rs
    run research/uriref/join python3 -I gen_cases.py
    run research/uriref/join python3 -I oracle_py.py
    run research/uriref/join go run oracle.go
    run research/uriref/join python3 -I build.py
    ;;

  cbor)
    need_python
    stage research/round33/cbor
    suite SUITE_CBOR research/round33/cbor/suite appendix_a.json:appendix_a.json
    expect crates/cbor/tests/corpus.rs
    run research/round33/cbor python3 -I gen.py
    ;;
  sfield)
    need_python
    stage research/round32/sfield
    local files=() f
    for f in item number string token binary boolean list dictionary examples key-generated large-generated; do
      files+=("$f.json:$f.json")
    done
    suite SUITE_SFIELD research/round32/sfield/suite "${files[@]}"
    expect crates/sfield/tests/corpus.rs
    run research/round32/sfield python3 -I gen.py
    ;;
  uritemplate)
    need_python
    stage research/round31/uritemplate
    suite SUITE_URITEMPLATE research/round31/uritemplate \
      spec-examples.json:spec-examples.json \
      spec-examples-by-section.json:spec-examples-by-section.json \
      extended-tests.json:extended-tests.json \
      negative-tests.json:negative-tests.json
    expect crates/uritemplate/tests/corpus.rs
    run research/round31/uritemplate python3 -I gen.py
    ;;
  jcs)
    need_python
    need_node
    stage research/round36/jcs
    local files=() f
    for f in arrays french structures unicode values weird; do
      files+=("testdata/input/$f.json:input/$f.json" "testdata/output/$f.json:output/$f.json")
    done
    suite SUITE_JCS research/round36/jcs/suite "${files[@]}"
    expect research/round36/jcs/numbers.tsv crates/jcs/tests/corpus.rs
    runsh research/round36/jcs 'node numbers.js > numbers.tsv'
    run research/round36/jcs python3 -I gen.py
    ;;
  jsonpatch)
    need_python
    need_npm
    need_net registry.npmjs.org
    stage research/round34/jsonpatch research/round35/jsonmergepatch
    suite SUITE_JSONPATCH research/round34/jsonpatch/suite tests.json:tests.json spec_tests.json:spec_tests.json
    expect crates/jsonpatch/tests/corpus.rs research/round35/jsonmergepatch/out.json crates/jsonpatch/tests/merge_corpus.rs
    run research/round34/jsonpatch python3 -I gen.py
    npm_ci research/round35/jsonmergepatch
    runsh research/round35/jsonmergepatch 'node probe.js > out.json'
    run research/round35/jsonmergepatch python3 -I gen.py
    ;;

  ghaflow)
    # The oracle is github.com itself (research/ghaflow/README.md). What can be
    # re-derived offline: the workflows and case list from cases.py, and
    # observed.json from the stored REST API answers in raw/.
    need_python
    stage research/ghaflow/oracle
    expect research/ghaflow/oracle/cases.json research/ghaflow/oracle/observed.json
    for f in "$ROOT"/research/ghaflow/oracle/workflows/*.yml; do
      expect "research/ghaflow/oracle/workflows/$(basename "$f")"
    done
    rm -rf "$TMP/research/ghaflow/oracle/workflows"
    runsh research/ghaflow/oracle 'python3 -I cases.py json > cases.json'
    run research/ghaflow/oracle python3 -I cases.py workflows workflows
    runsh research/ghaflow/oracle 'python3 -I collect.py build raw > observed.json'
    ;;
  codeowners)
    need_python
    need_go
    need_npm
    need_net registry.npmjs.org proxy.golang.org
    stage research/round26/co
    expect crates/codeowners/tests/corpus.rs
    npm_ci research/round26/co
    run research/round26/co python3 -I gen.py
    gomod research/round26/co
    ;;
  ecfg)
    need_python
    need_net pypi.org files.pythonhosted.org
    stage research/round24/ec
    git_fixture SUITE_EC_CORE research/round24/ec/core-test
    py_venv research/round24/ec/requirements.txt
    expect crates/ecfg/tests/corpus.rs
    run research/round24/ec python3 -I gen.py
    ;;
  globdiff)
    # GitHub Actions filters and CODEOWNERS: the oracle is github.com itself
    # (research/globdiff/github/README.md). Offline: the corpora are rebuilt
    # from the stored REST API answers in raw/, the Go-regexp model (Go
    # stdlib) must agree with every recorded answer, and it re-derives
    # github-model.txt.
    need_python
    need_go
    stage research/globdiff/github
    expect crates/globdiff/tests/corpus/github.txt crates/globdiff/tests/corpus/codeowners.txt \
      crates/globdiff/tests/corpus/github-model.txt
    local c=../../../crates/globdiff/tests/corpus
    runsh research/globdiff/github "python3 -I collect.py build raw/runs.json > $c/github.txt"
    runsh research/globdiff/github "python3 -I codeowners_probe.py build raw/codeowners-errors.json > $c/codeowners.txt"
    run research/globdiff/github/model go build -o ghamodel .
    run research/globdiff/github python3 -I check_model.py model/ghamodel "$c/github.txt"
    runsh research/globdiff/github "python3 -I gen_model.py model/ghamodel > $c/github-model.txt"
    ORACLES+=("github.com (recorded workflow runs, research/globdiff/github/raw)")
    # minimatch, picomatch, bash, git, EditorConfig, CPython, Go, BuildKit:
    need_npm
    need_go_toolchain "$ORACLE_GO_GLOBDIFF"
    need_net registry.npmjs.org pypi.org files.pythonhosted.org mirrors.edge.kernel.org github.com
    for t in cc make patch; do
      command -v "$t" >/dev/null || unverified "$t not found (needed to build the bash and git oracles)"
    done
    # bash 5.3 + patches 001-020 and git 2.56.1, from checksummed tarballs.
    ORACLES="$CACHE/globdiff-oracles" "$ROOT/research/globdiff/build-oracles.sh" >"$TMP/.oracles.log" 2>&1 \
      || { tail -n 20 "$TMP/.oracles.log" | sed 's/^/    /'; unverified "building bash 5.3 / git 2.56.1 failed (research/globdiff/build-oracles.sh)"; }
    stage research/globdiff
    git_fixture SUITE_GLOBDIFF_MINIMATCH research/globdiff/upstream-minimatch
    git_fixture SUITE_GLOBDIFF_PICOMATCH research/globdiff/upstream-picomatch
    expect research/globdiff/suites/minimatch.json research/globdiff/suites/picomatch.json \
      crates/globdiff/tests/corpus/random.txt crates/globdiff/tests/corpus/suites.txt \
      crates/globdiff/tests/corpus/findings.txt
    run research/globdiff python3 -I extract_suites.py --minimatch upstream-minimatch --picomatch upstream-picomatch
    npm_ci research/globdiff
    py_venv research/globdiff/requirements.txt
    # CPython 3.11.15 / 3.12.13 (recorded) and 3.14.6 / 3.15.0b4 (must answer
    # like 3.13) from `uv python install` (research/globdiff/pins.env).
    runsh research/globdiff './pythons.sh > .pythons'
    runsh research/globdiff 'cd go && GOFLAGS=-mod=readonly go build -o ../.gooracle .'
    gomod research/globdiff/go
    local gb="$CACHE/globdiff-oracles"
    runsh research/globdiff "set -- \$(cat .pythons); python3 -I gen.py --bash '$gb/bash-5.3/bin/bash' \
      --git '$gb/git-2.56.1/bin/git' --py311 \"\$1\" --py312 \"\$2\" --go ./.gooracle --compare-python \"\$3\" \"\$4\""
    ORACLES+=("bash 5.3 patches 001-020; git 2.56.1; CPython $(. "$ROOT/research/globdiff/pins.env"; echo "$PY_311 $PY_312 $PY_314 $PY_315") (uv)")
    ;;
  purl)
    need_python
    need_go
    need_net proxy.golang.org
    stage research/round28/purl
    expect crates/purl/tests/corpus.rs
    run research/round28/purl python3 -I gen.py
    gomod research/round28/purl
    ;;
  lockdiff)
    # npm 12's Arborist (loadVirtual), yarn 1's and Yarn 4's lockfile readers
    # and pnpm 8/10's readWantedLockfile re-read every committed npm, yarn
    # and pnpm lockfile, node-semver re-derives the change lists and version
    # answers, the three YAML readers re-load the YAML corpus, and attacks.py
    # re-derives the tampered lockfiles from the fixtures (gen.py). cargo
    # metadata, uv / Poetry / PDM / pip (pinned in
    # research/lockdiff/python/requirements.txt) and go (go mod edit -json,
    # readGoSum, go mod graph, x/mod/semver pinned in research/lockdiff/go)
    # re-read the Cargo, Python and Go fixtures, edge cases and tampered
    # copies, and packaging / poetry-core / x/mod / go/version re-answer the
    # PEP 440 and Go version tables (gen_formats.py).
    need_python
    need_npm
    need_go
    command -v cargo >/dev/null || unverified "cargo not found (cargo metadata is the Cargo.lock oracle)"
    ORACLES+=("$(cargo --version)")
    need_net registry.npmjs.org pypi.org files.pythonhosted.org proxy.golang.org index.crates.io static.crates.io github.com
    stage research/lockdiff crates/lockdiff/tests/data
    local f
    for f in "$ROOT"/crates/lockdiff/tests/data/oracle/*/* "$ROOT"/crates/lockdiff/tests/data/signals/* \
      "$ROOT"/crates/lockdiff/tests/data/tampered/* "$ROOT"/crates/lockdiff/tests/data/edge/*; do
      expect "${f#"$ROOT"/}"
    done
    expect crates/lockdiff/tests/data/changes.tsv crates/lockdiff/tests/data/semver.tsv \
      crates/lockdiff/tests/data/yaml/corpus.jsonl \
      crates/lockdiff/tests/data/pep440.tsv crates/lockdiff/tests/data/goversions.tsv \
      crates/lockdiff/tests/data/cargo/cargo-old-v1.lock crates/lockdiff/tests/data/cargo/cargo-old-v2.lock \
      crates/lockdiff/tests/data/cargo/cargo-new-v3.lock
    npm_ci research/lockdiff
    py_venv research/lockdiff/python/requirements.txt
    run research/lockdiff python3 -I gen.py
    run research/lockdiff python3 -I gen_formats.py
    ;;
  semverreq)
    need_python
    need_npm
    need_net registry.npmjs.org
    stage research/round27/ver
    expect crates/semverreq/tests/corpus.rs crates/semverreq/tests/data/desugar.tsv
    npm_ci research/round27/ver
    run research/round27/ver python3 -I gen.py
    run research/round27/ver node desugar.js
    ;;
  spdx)
    need_python
    need_npm
    need_net registry.npmjs.org
    stage research/round29/spdx research/round30/spdxsat
    expect crates/spdx/tests/corpus.rs crates/spdx/src/data.rs \
      crates/spdx/tests/satisfies_corpus.rs crates/spdx/src/ranges.rs
    npm_ci research/round29/spdx/js
    npm_ci research/round30/spdxsat/js
    run research/round29/spdx python3 -I gen.py
    run research/round30/spdxsat python3 -I gen.py
    ;;
  verdiff)
    need_python
    need_go
    need_npm
    need_net registry.npmjs.org proxy.golang.org pypi.org files.pythonhosted.org
    stage research/round25/ver research/verdiff/specifiers research/verdiff/pep508
    expect crates/verdiff/tests/corpus.rs \
      crates/verdiff/tests/data/spec-sets.tsv crates/verdiff/tests/data/spec-contains.tsv \
      crates/verdiff/tests/data/spec-filter.tsv crates/verdiff/tests/data/pep440-order.tsv \
      crates/verdiff/tests/data/pep508-reqs.tsv crates/verdiff/tests/data/pep508-markers.tsv \
      crates/verdiff/tests/data/pep508-envs.tsv
    npm_ci research/round25/ver
    py_venv research/round25/ver/requirements.txt
    run research/round25/ver python3 -I gen.py
    py_venv research/verdiff/specifiers/requirements.txt
    run research/verdiff/specifiers python3 -I gen.py
    py_venv research/verdiff/pep508/requirements.txt
    run research/verdiff/pep508 python3 -I gen.py
    gomod research/round25/ver
    ;;
  wheeltags)
    # packaging 26.3 + pip 26.3: file names, versions, platform and tag
    # lists, pip --platform lists, and real `pip install --dry-run` picks
    # from a directory of generated wheels (offline, --no-index).
    need_python
    need_net pypi.org files.pythonhosted.org
    stage research/wheeltags
    local f
    for f in versions filenames platforms tags pip check pip_e2e; do
      expect "crates/wheeltags/tests/data/$f.tsv"
    done
    expect crates/wheeltags/src/unicode.rs
    py_venv research/wheeltags/requirements.txt
    run research/wheeltags python3 -I gen.py
    ;;

  datefmt)
    # Fifteen formatters over the committed contexts x patterns
    # (research/datefmt/record.sh): java.time and SimpleDateFormat (JDK),
    # ICU4J 78.3 (Maven Central, sha256-checked), date-fns 4.4.0 (npm ci),
    # glibc strftime (gcc), CPython, Ruby and PHP strftime; moment and
    # Day.js (npm ci), Go layouts, PHP date(), .NET formats (SDK build) and
    # PostgreSQL to_char / MySQL DATE_FORMAT (Docker images). zonenames.tsv
    # also carries TZif footers of the system tz database, so a tzdata
    # release that changes a rule shows up here; src/zonenames.rs is
    # generated from it. The TZif files that record.sh copies are inputs of
    # the corpus test and not compared: their bytes follow the zic that built
    # them, and a rule that changes at a recorded instant changes an output.
    need_python
    need_npm
    need_cc
    need_java
    need_ruby
    need_php
    need_go
    need_dotnet
    need_docker "$ORACLE_POSTGRES_IMAGE" "$ORACLE_MYSQL_IMAGE"
    need_net registry.npmjs.org repo1.maven.org
    stage research/datefmt crates/datefmt/tests/data scripts/oracle-pins.env
    local d=crates/datefmt/tests/data f
    for f in java java-sdf icu date-fns glibc python ruby php moment dayjs go php-date postgres mysql dotnet; do
      expect "$d/$f.tsv" "$d/sweep-$f.tsv"
    done
    expect "$d/zonenames.tsv" crates/datefmt/src/zonenames.rs
    npm_ci research/datefmt/oracles/datefns
    npm_ci research/datefmt/oracles/moment
    run research/datefmt env DATEFMT_ORACLE_BUILD="$CACHE/datefmt-oracles" ./record.sh "$TMP/$d"
    run research/datefmt python3 -I gen_zonenames.py
    ORACLES+=("ICU4J 78.3" "tzdata $(sed -n 's/^# version //p;q' "${TZDIR:-/usr/share/zoneinfo}/tzdata.zi" 2>/dev/null || echo unknown)")
    ;;

  numguard) probes research/round19/intparse numguard c ;;
  floatparse) probes research/round20/floatparse floatparse c ;;
  hexguard) probes research/round21/hex hexguard ;;
  pctguard) probes research/round22/pct pctguard ;;
  jsonguard | qsguard)
    local dir=research/round17/json
    [ "$crate" = qsguard ] && dir=research/round16/querystring
    need_python
    need_go
    need_node
    stage "$dir"
    expect "$dir/cases.json" "$dir/o_go.json" "$dir/o_py.json" "$dir/o_node.json" "crates/$crate/tests/oracle.rs"
    run "$dir" python3 -I gen.py
    run "$dir" python3 -I py_probe.py
    run "$dir" node node_probe.js
    run "$dir" go run go_probe.go
    if [ "$crate" = jsonguard ]; then
      # How deep each parser reads nested arrays and objects; compare.py puts
      # the three answers side by side for tests/nesting.rs.
      expect "$dir/n_go.tsv" "$dir/n_py.tsv" "$dir/n_node.tsv" "crates/jsonguard/tests/data/nesting-record.tsv"
      run "$dir" python3 -I nesting_py.py
      run "$dir" node nesting_node.js
      run "$dir" go run nesting_go.go
      # What eight ways of reading JSON make of a document's bytes (a byte
      # order mark, UTF-16 and UTF-32, bytes that are not UTF-8, data after
      # the value); bytes/compare.py puts them side by side for tests/bytes.rs.
      expect "$dir/bytes/cases.json" "$dir/bytes/b_go.tsv" "$dir/bytes/b_py.tsv" "$dir/bytes/b_node.tsv" "crates/jsonguard/tests/data/bytes-record.tsv"
      run "$dir/bytes" python3 -I cases.py
      run "$dir/bytes" python3 -I probe.py
      run "$dir/bytes" go run probe.go
      run "$dir/bytes" node probe.js
      run "$dir/bytes" python3 -I compare.py
    fi
    run "$dir" python3 -I compare.py
    ;;
  cspguard)
    # Chromium is the oracle: gen.py writes the cases, oracle.js runs each
    # one in the pinned Chromium's headless shell and records what the browser
    # did (no server; Playwright answers every request).
    need_python
    need_npm
    need_net registry.npmjs.org
    stage research/cspguard
    expect crates/cspguard/tests/data/cases.jsonl crates/cspguard/tests/data/chromium.jsonl
    npm_ci research/cspguard
    need_chromium research/cspguard shell
    run research/cspguard python3 -I gen.py
    run research/cspguard node oracle.js
    ;;
  pathguard)
    # Path APIs of five languages over cases.txt, then each language replays
    # the escape-check idioms over idiom_cases.tsv (committed input: the
    # witnesses pathguard's own search found, see research/pathguard/README.md).
    # Go's Windows filepath is re-extracted from the pinned GOROOT first.
    local dir=research/pathguard data=crates/pathguard/tests/data
    need_python
    need_go
    need_node
    need_java
    need_rustc
    # sun.jnu.encoding follows the locale; under POSIX/C it is ASCII and
    # non-ASCII path strings would become '?'.
    export LC_ALL=C.UTF-8
    stage "$dir"
    expect "$dir/cases.txt" "$dir/go/winpath/winpath.go" \
      "$data/py.tsv" "$data/node.tsv" "$data/go.tsv" "$data/java.tsv" "$data/rust.tsv" \
      "$data/idioms-py.tsv" "$data/idioms-node.tsv" "$data/idioms-go.tsv" \
      "$data/idioms-java.tsv" "$data/idioms-rust.tsv"
    run "$dir" python3 -I cases.py
    run "$dir" python3 -I py_probe.py
    run "$dir" node node_probe.js
    run "$dir/go" go run ./extract
    run "$dir/go" go run .
    run "$dir" java Probe.java
    runsh "$dir" 'rustc -O -o rust_probe rust_probe.rs && ./rust_probe'
    run "$dir" python3 -I idioms.py
    run "$dir" node idioms.js
    run "$dir/go" go run ./idioms
    run "$dir" java Idioms.java
    runsh "$dir" 'rustc -O -o idioms_rs idioms.rs && ./idioms_rs'
    ;;
  imgref)
    need_python
    need_go_toolchain "$ORACLE_GO_IMGREF"
    stage research/round23/img
    expect research/round23/img/golden.tsv crates/imgref/tests/golden.rs
    runsh research/round23/img 'go run gen.go > golden.tsv'
    run research/round23/img python3 -I gen.py
    gomod research/round23/img
    ;;

  corsguard)
    # The pinned Chromium runs every corpus case against local servers.
    local dir=research/corsguard/oracle
    need_python
    need_npm
    need_net registry.npmjs.org
    stage research/corsguard
    expect crates/corsguard/tests/data/corpus.jsonl crates/corsguard/tests/data/chromium.jsonl
    npm_ci "$dir"
    need_chromium "$dir"
    run "$dir" python3 -I gen.py ../../../crates/corsguard/tests/data/corpus.jsonl
    run "$dir" node run.mjs ../../../crates/corsguard/tests/data/corpus.jsonl ../../../crates/corsguard/tests/data/chromium.jsonl
    ;;

  httpcache)
    # npm http-cache-semantics (package-lock) over the generated scenarios, and
    # the pinned Chromium over the representative cases.
    local lib=research/httpcache/oracle chr=research/httpcache/chromium data=../../../crates/httpcache/tests/data
    need_python
    need_npm
    need_net registry.npmjs.org
    stage research/httpcache
    expect crates/httpcache/tests/data/corpus.jsonl crates/httpcache/tests/data/hcs.jsonl \
      crates/httpcache/tests/data/chromium-cases.jsonl crates/httpcache/tests/data/chromium.jsonl
    npm_ci "$lib"
    npm_ci "$chr"
    need_chromium "$chr"
    run "$lib" python3 -I gen.py "$data/corpus.jsonl"
    run "$lib" env TZ=UTC node run.js "$data/corpus.jsonl" "$data/hcs.jsonl"
    run "$chr" python3 -I cases.py "$data/chromium-cases.jsonl"
    run "$chr" node run.mjs "$data/chromium-cases.jsonl" "$data/chromium.jsonl"
    ;;

  robotsguard)
    # google/robotstxt at a pinned commit (CMake build, abseil pinned) and
    # five CPython interpreters: the 3.13 pin plus 3.12.13, 3.13.13, 3.14.4
    # and 3.14.6 from `uv python install` (research/robotsguard/oracle/pins.env).
    need_python
    command -v cmake >/dev/null || unverified "cmake not found (google/robotstxt is built with CMake)"
    command -v c++ >/dev/null || unverified "c++ not found (google/robotstxt is C++17)"
    need_net github.com pypi.org files.pythonhosted.org
    stage research/robotsguard
    py_venv research/robotsguard/oracle/requirements.txt
    expect crates/robotsguard/tests/data/oracle.txt crates/robotsguard/src/pytables.rs
    run research/robotsguard oracle/pythons.sh
    runsh research/robotsguard "oracle/build.sh '$CACHE/robotsguard' > .gprobe"
    ORACLES+=("$(head -1 "$TMP/research/robotsguard/.gprobe")")
    run research/robotsguard python3 -I gen_cases.py cases.txt
    runsh research/robotsguard 'python3 -I oracle/run.py cases.txt run.out --gprobe "$(tail -1 .gprobe)"'
    say "$(grep -h '^run.py:' "$TMP"/.step*.log | tail -1)"
    run research/robotsguard python3 -I record.py run.out
    run research/robotsguard python3 -I gen_tables.py
    ;;

  textmeasure)
    # Unicode 17.0 GraphemeBreakTest.txt (unicode.org), Intl.Segmenter of Node 22
    # with ICU 78 (Unicode 17.0), and Python wcwidth 0.8.3 (the last release on
    # Unicode 17.0) over the deterministic corpus (research/textmeasure/oracle).
    need_python
    need_node
    local uv
    uv="$(node -p process.versions.unicode)"
    [ "$uv" = 17.0 ] || unverified "node's ICU implements Unicode $uv; the corpus is Unicode 17.0 (ICU 78)"
    need_net www.unicode.org pypi.org files.pythonhosted.org
    stage research/textmeasure/oracle
    py_venv research/textmeasure/oracle/requirements.txt
    local d=crates/textmeasure/tests/data
    expect $d/GraphemeBreakTest.txt $d/corpus.txt $d/icu_graphemes.txt $d/wcwidth_strings.txt $d/wcwidth_codepoints.txt
    run research/textmeasure/oracle curl -fsSL --retry 3 -o "$TMP/$d/GraphemeBreakTest.txt" \
      https://www.unicode.org/Public/17.0.0/ucd/auxiliary/GraphemeBreakTest.txt
    ORACLES+=("unicode.org UCD 17.0.0 GraphemeBreakTest.txt" "Node ICU $(node -p process.versions.icu)")
    runsh research/textmeasure/oracle "python3 -I corpus.py 15000 17 > '$TMP/$d/corpus.txt'"
    runsh research/textmeasure/oracle "node segment.js < '$TMP/$d/corpus.txt' > '$TMP/$d/icu_graphemes.txt'"
    runsh research/textmeasure/oracle "python3 -I wcwidth_strings.py < '$TMP/$d/corpus.txt' > '$TMP/$d/wcwidth_strings.txt'"
    runsh research/textmeasure/oracle "python3 -I wcwidth_codepoints.py > '$TMP/$d/wcwidth_codepoints.txt'"
    # Platform units (research/textmeasure/platforms): twitter-text 3.1.0 with
    # twemoji-parser, sms-segments-calculator and split-sms (npm, package-lock),
    # CPython's cp949/euc_kr codecs, twitter-text's conformance/validate.yml at
    # the pinned commit, and the expressions twitter-text builds (x_tables.rs).
    # The database results (db_*.txt) need Docker: `make -C crates/textmeasure
    # db-oracle`; the Chromium form bytes: research/textmeasure/probes.
    need_npm
    need_net registry.npmjs.org raw.githubusercontent.com
    stage research/textmeasure/platforms
    expect $d/platform_corpus.jsonl $d/x_twitter_text.txt $d/sms_calculators.txt $d/legacy_python.txt \
      $d/x_conformance.txt crates/textmeasure/src/x_tables.rs
    npm_ci research/textmeasure/platforms
    py_venv research/textmeasure/platforms/requirements.txt
    local tt="${SUITE_TWITTER_TEXT%@*}" tref="${SUITE_TWITTER_TEXT#*@}"
    [ "${ORACLE_DRIFT_UPSTREAM:-0}" = 1 ] && tref=HEAD
    run research/textmeasure/platforms curl -fsSL --retry 3 --max-time 60 -o validate.yml \
      "https://raw.githubusercontent.com/$tt/$tref/conformance/validate.yml"
    ORACLES+=("$tt@${tref:0:12} conformance/validate.yml")
    local p=research/textmeasure/platforms
    runsh $p "python3 -I corpus.py 8000 23 > '$TMP/$d/platform_corpus.jsonl'"
    runsh $p "node x_oracle.js v3 < '$TMP/$d/platform_corpus.jsonl' > '$TMP/$d/x_twitter_text.txt'"
    runsh $p "node sms_oracle.js < '$TMP/$d/platform_corpus.jsonl' > '$TMP/$d/sms_calculators.txt'"
    runsh $p "python3 -I legacy_python.py < '$TMP/$d/platform_corpus.jsonl' > '$TMP/$d/legacy_python.txt'"
    run $p python3 -I x_conformance.py validate.yml "$TMP/$d/x_conformance.txt"
    run $p node gen_x_tables.js "$TMP/crates/textmeasure/src/x_tables.rs"
    ;;

  unorm)
    # The official UCD 18.0.0 files from unicode.org (sha256-pinned in
    # research/unorm/SOURCES.sha256) re-derive the tables, the stripped
    # NormalizationTest.txt and the oracle inputs; Node's
    # String.prototype.normalize (ICU) and CPython's unicodedata re-derive the
    # recorded answers.
    need_python
    need_node
    need_net www.unicode.org
    stage research/unorm
    expect crates/unorm/src/tables.rs crates/unorm/tests/data/NormalizationTest.txt \
      crates/unorm/tests/data/oracle-cases.txt \
      crates/unorm/tests/data/oracle-node.txt crates/unorm/tests/data/oracle-python.txt
    run research/unorm ./fetch.sh "$CACHE/unorm-ucd"
    run research/unorm python3 -I gen_tables.py "$CACHE/unorm-ucd" ../../crates/unorm/src/tables.rs
    run research/unorm python3 -I make_test_data.py "$CACHE/unorm-ucd" ../../crates/unorm/tests/data
    runsh research/unorm/oracle "python3 -I cases.py '$CACHE/unorm-ucd' > ../../../crates/unorm/tests/data/oracle-cases.txt"
    runsh research/unorm/oracle 'node node_probe.js > ../../../crates/unorm/tests/data/oracle-node.txt'
    runsh research/unorm/oracle 'python3 -I py_probe.py > ../../../crates/unorm/tests/data/oracle-python.txt'
    ORACLES+=("unicode.org UCD 18.0.0 (sha256-pinned)" "$(node -p '"ICU " + process.versions.icu + " (Unicode " + process.versions.unicode + ")"')")
    ;;

  composespec)
    # docker compose v5.8.1's own `config` command (with the compose-go v2.17.0
    # loader it embeds), pinned in research/composespec/oracle/go.mod and run
    # in-process over every generated case, on the toolchain that go.mod
    # requires. record.py runs it twice and refuses results that depend on Go
    # map order. src/gotypes.rs (the Go struct layout the engine binds to) is
    # re-derived from compose-go's own types by typedump + gentypes.py.
    need_python
    need_go_toolchain "$ORACLE_GO_COMPOSESPEC"
    stage research/composespec
    expect crates/composespec/tests/data/cases.jsonl crates/composespec/tests/data/oracle.jsonl \
      crates/composespec/src/gotypes.rs
    runsh research/composespec/typedump 'go run . > ../types.json'
    runsh research/composespec 'python3 -I gentypes.py types.json > ../../crates/composespec/src/gotypes.rs'
    run research/composespec python3 -I gen.py ../../crates/composespec/tests/data/cases.jsonl
    run research/composespec python3 -I record.py ../../crates/composespec/tests/data/cases.jsonl \
      ../../crates/composespec/tests/data/oracle.jsonl --runs 2
    ORACLES+=("$(awk '$1 ~ /docker\/compose\/v5$|compose-spec\/compose-go\/v2$/ {print $1"@"$2}' \
      "$ROOT/research/composespec/oracle/go.mod" | tr '\n' ' ')")
    ;;

  yamlguard)
    # The vendored yaml-test-suite is re-derived from the pinned data commit
    # (vendor.py writes suite/MANIFEST; tests/suite.rs holds the vendored files
    # to it), and the three pinned YAML parsers (libfyaml built with CMake, the
    # spec-generated reference parser, eemeli/yaml) re-record the verdicts of
    # tests/data/differential.tsv. The 13 pinned YAML readers of the reader
    # models (PyYAML, ruamel, Psych, SnakeYAML, go-yaml v2/v3, kubectl's
    # sigs.k8s.io/yaml, compose-go, js-yaml 4.1/4.3/5, eemeli/yaml, GitHub's
    # workflow parser) re-record tests/data/readers.tsv.
    need_python
    need_npm
    need_cc
    need_go
    need_java
    need_ruby
    command -v cmake >/dev/null || unverified "cmake not found (libfyaml is built with CMake)"
    need_net github.com raw.githubusercontent.com registry.npmjs.org pypi.org files.pythonhosted.org proxy.golang.org repo1.maven.org
    stage research/yamlguard crates/yamlguard/suite
    rm -rf "$TMP/crates/yamlguard/suite/yaml-test-suite" "$TMP/research/yamlguard/readers/bin"
    git_fixture SUITE_YAML research/yamlguard/upstream
    expect crates/yamlguard/suite/MANIFEST crates/yamlguard/tests/data/differential.tsv crates/yamlguard/tests/data/readers.tsv
    run research/yamlguard python3 -I vendor.py upstream ../../crates/yamlguard/suite
    suite SUITE_YAML_LICENSE crates/yamlguard/suite/yaml-test-suite License:LICENSE
    npm_ci research/yamlguard/oracles/node
    run research/yamlguard/oracles ./install.sh
    run research/yamlguard/diff python3 -I record.py --no-yamlguard
    npm_ci research/yamlguard/readers/node
    run research/yamlguard/readers ./install.sh
    run research/yamlguard/readers python3 -I record.py
    ORACLES+=("$(sed -n 's/^\(LIBFYAML\|REFPARSER\)=//p' "$ROOT/research/yamlguard/oracles/pins.env" | cut -c1-40 | tr '\n' ' ')")
    ORACLES+=("readers: $(tr '\n' ';' < "$TMP/research/yamlguard/readers/pins.txt")")
    ;;

  *)
    unverified "no recipe yet"
    ;;
  esac
}

recipe

# ---------------------------------------------------------------------------
# Compare.
# ---------------------------------------------------------------------------
[ "${#EXPECT[@]}" -gt 0 ] || { say "recipe declared no outputs"; say "DRIFT"; exit 1; }
drift=0
for p in "${EXPECT[@]}"; do
  if [ ! -f "$TMP/$p" ]; then
    say "MISSING  $p (the oracle run did not produce it)"
    drift=1
  elif [ ! -f "$ROOT/$p" ]; then
    say "NEW      $p (re-derived but not committed)"
    drift=1
  elif cmp -s "$ROOT/$p" "$TMP/$p"; then
    say "same     $p ($(wc -l <"$ROOT/$p" | tr -d ' ') lines, sha256 $(sha256sum "$ROOT/$p" | cut -c1-12))"
  else
    say "DIFFERS  $p"
    diff -u --label "committed/$p" --label "oracle/$p" "$ROOT/$p" "$TMP/$p" | head -n 40 | sed 's/^/    /' || true
    drift=1
  fi
done
say "oracle: $(IFS=';'; echo "${ORACLES[*]}" | sed 's/;/; /g')"
if [ "${#UNPINNED[@]}" -gt 0 ]; then
  say "unpinned: $(IFS=';'; echo "${UNPINNED[*]}" | sed 's/;/; /g')"
fi
if [ "$drift" -ne 0 ]; then
  say "DRIFT (committed corpus does not match what the pinned oracle produces)"
  exit 1
fi
if [ "${#UNPINNED[@]}" -gt 0 ]; then
  say "VERIFIED-UNPINNED (${#EXPECT[@]} files identical, but with a non-pinned toolchain)"
else
  say "VERIFIED (${#EXPECT[@]} files identical to the pinned oracle's output)"
fi
