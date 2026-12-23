#!/usr/bin/env bash
# Install the pinned YAML readers that research/yamlguard/readers records:
#   bin/venv          PyYAML and ruamel.yaml (py/requirements.txt, exact pins)
#   bin/snakeyaml.jar SnakeYAML from Maven Central, sha256-checked
#   bin/readers-go    go-yaml v2 and v3, sigs.k8s.io/yaml + apimachinery,
#                     compose-go (go/go.mod + go/go.sum)
#   node/node_modules js-yaml 4.1, 4.3 and 5, eemeli/yaml, @actions/workflow-parser
#                     (node/package-lock.json)
# Ruby's Psych is the one bundled with Ruby; its version is checked.
# Needs python3, java 11+, go (the toolchain in go.mod is fetched if needed),
# node + npm, ruby, and network on the first run. Writes bin/ and pins.txt.
set -euo pipefail
cd "$(dirname "$0")"
mkdir -p bin

SNAKEYAML_VERSION=2.7
SNAKEYAML_SHA256=2e194eba45a67dee19a4e272f4a04b18de8054e9f598b094382f6dae0b0e4b5e
PSYCH_VERSION=5.1.2

if [ ! -x bin/venv/bin/python ] || ! cmp -s py/requirements.txt bin/venv/.pinned; then
  rm -rf bin/venv
  python3 -m venv bin/venv
  bin/venv/bin/pip install -q --disable-pip-version-check -r py/requirements.txt
  cp py/requirements.txt bin/venv/.pinned
fi

if ! echo "$SNAKEYAML_SHA256  bin/snakeyaml.jar" | sha256sum -c --status 2>/dev/null; then
  curl -sSfL -o bin/snakeyaml.jar \
    "https://repo1.maven.org/maven2/org/yaml/snakeyaml/$SNAKEYAML_VERSION/snakeyaml-$SNAKEYAML_VERSION.jar"
  echo "$SNAKEYAML_SHA256  bin/snakeyaml.jar" | sha256sum -c --status
fi

# go/go.mod asks for a newer toolchain than the go on PATH may be.
export GOFLAGS=-mod=readonly GOTOOLCHAIN=auto
(cd go && go build -o ../bin/readers-go .)

(cd node && { [ -d node_modules ] || npm ci --ignore-scripts --no-audit --no-fund --loglevel=error; })

psych=$(ruby -e 'require "psych"; print Psych::VERSION')
if [ "$psych" != "$PSYCH_VERSION" ]; then
  echo "install.sh: Ruby's Psych is $psych, the record was made with $PSYCH_VERSION" >&2
  exit 1
fi

{
  echo "PyYAML $(bin/venv/bin/python -c 'import yaml; print(yaml.__version__)')"
  echo "ruamel.yaml $(bin/venv/bin/python -c 'import ruamel.yaml; print(ruamel.yaml.__version__)')"
  echo "Psych $psych (Ruby $(ruby -e 'print RUBY_VERSION.split(".")[0, 2].join(".")'))"
  # !!binary goes through the runtime's base64: CPython's binascii (PyYAML,
  # ruamel) and Node's Buffer (eemeli/yaml) read padding their own way.
  echo "CPython $(bin/venv/bin/python -c 'import sys; print("%d.%d" % sys.version_info[:2])')"
  echo "Node $(node -p 'process.versions.node.split(".")[0]')"
  echo "SnakeYAML $SNAKEYAML_VERSION"
  (cd go && go list -m -f '{{.Path}} {{.Version}}' gopkg.in/yaml.v2 gopkg.in/yaml.v3 sigs.k8s.io/yaml k8s.io/apimachinery \
    github.com/compose-spec/compose-go/v2 go.yaml.in/yaml/v2 go.yaml.in/yaml/v4)
  (cd node && node -e 'const l=require("./package-lock.json");for (const n of ["js-yaml-4.1","js-yaml-4.3","js-yaml","yaml","@actions/workflow-parser"]) console.log((n.startsWith("js-yaml-")?"js-yaml":n)+" "+l.packages["node_modules/"+n].version)')
} > pins.txt
echo "readers: $(tr '\n' ';' < pins.txt)"
