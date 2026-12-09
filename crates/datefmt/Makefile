# datefmt gate. Run from the repository root as `make verify.datefmt`, or
# here as `make verify`.
#
# verify (quick, no network, no oracles; about 20 s on 4 vCPU when the crate
# builds from scratch):
#   hygiene   no_std + alloc, forbid(unsafe_code), no `unsafe` anywhere in src/
#             (zero external dependencies is checked by the root Makefile)
#   wasm      the library builds for wasm32-unknown-unknown without std
#   test      cargo test --release: the oracle corpus (601,196 recorded
#             instant x pattern outputs of java.time, SimpleDateFormat, ICU4J,
#             date-fns, glibc, CPython, Ruby and PHP strftime, moment, Day.js,
#             Go, PHP date(), PostgreSQL, MySQL and .NET: 0 mismatches
#             required), 3,003 recorded zone names, translate and lint cases,
#             every verified translation of the practical patterns rechecked
#             at the 1,580 corpus instants, unit and doc tests
#   cli       the datefmt binary follows CLI.md (scripts/cli-conformance.py)
#
# verify-full (needs java + javac 21, node + npm 22, python3 3.13, ruby 3.3,
# php 8.3, gcc, go 1.24, the .NET 8 SDK, a Docker daemon for the PostgreSQL
# and MySQL images, curl; network for the first ICU4J, npm and image
# downloads):
#   drift     re-run all fifteen oracles over every case and the zone-name
#             probes, regenerate src/zonenames.rs and copy tests/data/tzif:
#             45 files byte-identical (scripts/oracle-drift.sh datefmt)
#   tzdata    the 52 built-in POSIX rules give the same offsets and
#             abbreviations as the system tz database every 15 minutes
#             2024-2037
#   cases     research/datefmt/gen_cases.py reproduces the committed case lists

SHELL := /bin/bash
.SHELLFLAGS := -o pipefail -c
CARGO ?= cargo
PY ?= python3
ROOT := ../..
R := $(ROOT)/research/datefmt

.PHONY: verify verify-full hygiene wasm test cli drift tzdata cases

verify: hygiene wasm test cli

hygiene:
	@grep -qx '#!\[no_std\]' src/lib.rs || { echo 'datefmt: src/lib.rs is not #![no_std]'; exit 1; }
	@grep -qx '#!\[forbid(unsafe_code)\]' src/lib.rs || { echo 'datefmt: missing #![forbid(unsafe_code)]'; exit 1; }
	@! grep -rnw unsafe src --include=*.rs | grep -v 'forbid(unsafe_code)' || { echo 'datefmt: unsafe in src/'; exit 1; }
	@echo 'datefmt: no_std, forbid(unsafe_code), no unsafe blocks'

wasm:
	$(CARGO) build -q -p datefmt --lib --no-default-features --target wasm32-unknown-unknown
	@echo 'datefmt: wasm32-unknown-unknown no_std build ok'

LOG := $(ROOT)/target/datefmt-test.log
test:
	@mkdir -p $(ROOT)/target
	$(CARGO) test -q --release -p datefmt -- --nocapture > $(LOG) 2>&1 || { tail -60 $(LOG); exit 1; }
	@grep -oE '(corpus total|zone names|translate):.*' $(LOG)
	@grep -qE 'corpus total: [0-9]+ cases, 0 mismatches$$' $(LOG) || { echo 'datefmt: corpus summary missing'; exit 1; }
	@grep -qE 'zone names: [0-9]+ cases, 0 mismatches$$' $(LOG) || { echo 'datefmt: zone-name summary missing'; exit 1; }

cli:
	$(CARGO) build -q -p datefmt --bin datefmt
	$(PY) $(ROOT)/scripts/cli-conformance.py --no-build datefmt

verify-full: verify drift tzdata cases

drift:
	$(ROOT)/scripts/oracle-drift.sh datefmt

tzdata:
	$(CARGO) test -q --release -p datefmt --test tzdata -- --ignored --nocapture 2>&1 | grep -E '^tzdata:'

cases:
	$(PY) -I $(R)/gen_cases.py --check
