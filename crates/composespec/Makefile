# composespec gate. Run from the repository root as `make verify.composespec`, or
# here as `make verify`.
#
# verify (quick, no network, no Go; about 40 s on 4 vCPU from a cold build, a few
# seconds warm):
#   hygiene   no_std + alloc, forbid(unsafe_code), no `unsafe` anywhere in src/
#             (zero external dependencies is checked by the root Makefile)
#   wasm      the library builds for wasm32-unknown-unknown without std
#   test      cargo test --release:
#             - the recorded corpus: all 4,627 cases of tests/data/cases.jsonl
#               against what docker compose v5.8.1's own `config` command printed
#               (tests/data/oracle.jsonl): the same YAML byte for byte or the same
#               error message, and the same warnings; only the 24 cases with a raw
#               U+2028/U+2029 in a compose file may be reported as unsupported
#             - API (in-memory file system, variable provenance, warning and error
#               kinds), the raw env_file parser, the command-line tool, unit tests
#
# verify-full (needs python3 and Go with network on the first run, to fetch the
# pinned go1.26.11 toolchain and modules):
#   drift        scripts/oracle-drift.sh composespec: cases.jsonl, oracle.jsonl
#                and src/gotypes.rs re-derived from the pinned docker compose /
#                compose-go in a scratch tree, byte for byte
#   dockercheck  docker compose v5.8.1 built from the same pinned module, run as
#                a real CLI process over every case (research/composespec/
#                dockercheck.py): its stdout, error and warnings equal the record

SHELL := /bin/bash
.SHELLFLAGS := -o pipefail -c
CARGO ?= cargo
PY ?= python3
ROOT := ../..
R := $(ROOT)/research/composespec
GO_TOOLCHAIN := $(shell sed -n 's/^ORACLE_GO_COMPOSESPEC=//p' $(ROOT)/scripts/oracle-pins.env)

.PHONY: verify verify-full hygiene wasm test drift dockercheck

verify: hygiene wasm test

hygiene:
	@grep -qx '#!\[no_std\]' src/lib.rs || { echo 'composespec: src/lib.rs is not #![no_std]'; exit 1; }
	@grep -qx '#!\[forbid(unsafe_code)\]' src/lib.rs || { echo 'composespec: missing #![forbid(unsafe_code)]'; exit 1; }
	@! grep -rnw unsafe src --include=*.rs | grep -v 'forbid(unsafe_code)' || { echo 'composespec: unsafe in src/'; exit 1; }
	@echo 'composespec: no_std, forbid(unsafe_code), no unsafe blocks'

wasm:
	$(CARGO) build -q -p composespec --lib --no-default-features --target wasm32-unknown-unknown
	@echo 'composespec: wasm32-unknown-unknown no_std build ok'

LOG := $(ROOT)/target/composespec-test.log
test:
	@mkdir -p $(ROOT)/target
	$(CARGO) test -q --release -p composespec -- --nocapture > $(LOG) 2>&1 || { tail -60 $(LOG); exit 1; }
	@grep -oE '^oracle: .*' $(LOG)
	@grep -qE '^oracle: 4627 cases \([0-9]+ ok, [0-9]+ errors, 24 unsupported\), 0 mismatches' $(LOG) || { echo 'composespec: corpus summary missing'; exit 1; }
	@! grep -qE '^test result: FAILED' $(LOG) || { echo 'composespec: a test failed'; exit 1; }
	@echo "composespec: $$(awk '/^test result: ok\./ {n += $$4} END {print n}' $(LOG)) tests passed"

verify-full: verify drift dockercheck

drift:
	$(ROOT)/scripts/oracle-drift.sh composespec

DOCKER_COMPOSE := $(ROOT)/target/composespec-docker-compose
dockercheck:
	cd $(R)/oracle && GOTOOLCHAIN=go$(GO_TOOLCHAIN) GOFLAGS=-mod=readonly go build \
	  -ldflags '-X github.com/docker/compose/v5/internal.Version=v5.8.1' \
	  -o $(abspath $(DOCKER_COMPOSE)) github.com/docker/compose/v5/cmd
	$(PY) -I $(R)/dockercheck.py tests/data/cases.jsonl tests/data/oracle.jsonl --standalone $(abspath $(DOCKER_COMPOSE))
