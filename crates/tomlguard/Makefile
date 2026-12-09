# tomlguard gate. Run from the repository root as `make verify.tomlguard`, or
# here as `make verify`.
#
# verify (quick, no network, no oracles; about 30 s on 4 vCPU from a cold
# build, a few seconds warm):
#   hygiene   no_std + alloc, forbid(unsafe_code), no `unsafe` anywhere in src/
#             (zero external dependencies is checked by the root Makefile)
#   wasm      the library builds for wasm32-unknown-unknown without std
#   test      cargo test --release:
#             - toml-test 1.0.0 and 1.1.0 lists (vendored, commit 96fd088):
#               every valid file gives the expected value, every invalid file
#               is rejected, 0 mismatches required
#             - files whose label differs between the lists, under the other
#               version; the version detector on every valid file
#             - 6,237-case integer boundary sweep against an i128 oracle
#             - version/detector/downgrade/lint properties on the corpus and
#               on TOMLGUARD_MUTANTS mutants (default 500,000)
#             - lint corpus findings, and every rule's claim against the
#               recorded runs of 13 parsers (tests/data/oracle_record.tsv)
#             - command-line tool, doc tests
#
# verify-full (needs go, node + npm, python3 + pip, cargo; network on the
# first run):
#   oracles   install the 13 pinned parsers (research/tomlguard/oracles)
#   tomltest  the official toml-test runner at the vendored commit, against
#             the tomlguard binary pinned to 1.0 and to 1.1: 0 failures
#   record    re-run the parsers over the lint corpus: byte-identical record
#   survey    re-run them over all of toml-test: summary table unchanged
#   findings  every FINDINGS.md case reproduces, tomlguard gives the reference
#   scale     15 MB generated documents: same value as tomllib, tomli,
#             BurntSushi, go-toml and toml 1.2.3; throughput printed
#   mutants   the property test with FULL_MUTANTS mutants (default 5,000,000)

SHELL := /bin/bash
.SHELLFLAGS := -o pipefail -c
CARGO ?= cargo
PY ?= python3
ROOT := ../..
R := $(ROOT)/research/tomlguard
MUTANTS ?= 500000
FULL_MUTANTS ?= 5000000

.PHONY: verify verify-full hygiene wasm test oracles tomltest record survey findings scale mutants

verify: hygiene wasm test

hygiene:
	@grep -qx '#!\[no_std\]' src/lib.rs || { echo 'tomlguard: src/lib.rs is not #![no_std]'; exit 1; }
	@grep -qx '#!\[forbid(unsafe_code)\]' src/lib.rs || { echo 'tomlguard: missing #![forbid(unsafe_code)]'; exit 1; }
	@! grep -rnw unsafe src --include=*.rs | grep -v 'forbid(unsafe_code)' || { echo 'tomlguard: unsafe in src/'; exit 1; }
	@echo 'tomlguard: no_std, forbid(unsafe_code), no unsafe blocks'

wasm:
	$(CARGO) build -q -p tomlguard --lib --no-default-features --target wasm32-unknown-unknown
	@echo 'tomlguard: wasm32-unknown-unknown no_std build ok'

LOG := $(ROOT)/target/tomlguard-test.log
test:
	@mkdir -p $(ROOT)/target
	TOMLGUARD_MUTANTS=$(MUTANTS) $(CARGO) test -q --release -p tomlguard -- --nocapture > $(LOG) 2>&1 || { tail -60 $(LOG); exit 1; }
	@grep -oE '(suite|integers|properties|lint): .*' $(LOG)
	@grep -qE 'suite: toml-test 1.0.0: 717 files \(208 valid, 509 invalid\), 0 mismatches' $(LOG) || { echo 'tomlguard: 1.0.0 suite summary missing'; exit 1; }
	@grep -qE 'suite: toml-test 1.1.0: 720 files \(218 valid, 502 invalid\), 0 mismatches' $(LOG) || { echo 'tomlguard: 1.1.0 suite summary missing'; exit 1; }
	@grep -qE 'properties: [0-9]+ mutants .*, 0 violations' $(LOG) || { echo 'tomlguard: mutant summary missing'; exit 1; }

verify-full: verify oracles tomltest record survey findings scale mutants

oracles:
	$(R)/oracles/install.sh

tomltest:
	$(CARGO) build -q --release -p tomlguard
	$(R)/toml-test.sh

record:
	$(CARGO) build -q --release -p tomlguard
	$(PY) $(R)/oracles/record.py --check

survey:
	$(CARGO) build -q --release -p tomlguard
	$(PY) $(R)/survey/survey.py --check

findings:
	$(CARGO) build -q --release -p tomlguard
	$(PY) $(R)/findings/findings.py | tail -1

scale:
	$(CARGO) build -q --release -p tomlguard
	$(PY) $(R)/scale/scale.py

mutants:
	TOMLGUARD_MUTANTS=$(FULL_MUTANTS) $(CARGO) test -q --release -p tomlguard --test properties -- --nocapture 2>&1 | grep -E '^\.?properties: ' | sed 's/^\.//'
