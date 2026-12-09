# yamlguard gate. Run from the repository root as `make verify.yamlguard`, or
# here as `make verify`.
#
# verify (quick, no network, no oracles; about 30 s on 4 vCPU from a cold
# build, a few seconds warm):
#   hygiene   no_std + alloc, forbid(unsafe_code), no `unsafe` anywhere in src/
#             (zero external dependencies is checked by the root Makefile)
#   wasm      the library builds for wasm32-unknown-unknown without std
#   test      cargo test --release:
#             - yaml-test-suite data-2022-01-17 (vendored, commit 6e6c296):
#               all 402 cases, every valid case gives exactly the expected
#               event stream and every error case is rejected; all 279 in.json
#               files equal the JSON conversion; the vendored files match
#               suite/MANIFEST
#             - 3,000 recorded mutants: the YAML reference parser's verdict
#               except the 21 reviewed rows of tests/data/divergences.tsv,
#               where libfyaml or eemeli/yaml agrees with yamlguard
#             - properties on the corpus and YAMLGUARD_MUTANTS mutants
#               (default 300,000): event grammar, exact marks, load/events
#               agreement, the depth limit, JSON output, UTF-16/32 decoding
#             - resource limits (billion laughs, recursive aliases, 200,000
#               nested brackets), API, command-line tool, doc tests
#             - reader models: 3,804 recorded streams read by 13 pinned YAML
#               readers (tests/data/readers.tsv); for every (case, reader)
#               the model gives the library's canonical result, except the
#               3 reviewed rows of tests/data/reader-exceptions.tsv; and the
#               node-by-node readings behind `yamlguard readers` match the
#               same recordings on every one-entry case
#
# verify-full (needs python3, node + npm, git, cmake, a C compiler; network
# on the first run):
#   oracles   build/install the pinned parsers (research/yamlguard/oracles)
#   record    re-run them over the 3,000 mutants: byte-identical record
#   survey    20,000 fresh mutants (seed 2): at most 10 where yamlguard agrees
#             with none of the three parsers
#   readers   install the 13 pinned YAML readers (research/yamlguard/readers;
#             also needs go, java 21 and ruby 3.3) and re-record
#             tests/data/readers.tsv: byte-identical
#   drift     scripts/oracle-drift.sh yamlguard (suite re-vendored from the
#             pinned commit, both records re-derived in a scratch tree)
#   mutants   the property test with FULL_MUTANTS mutants (default 5,000,000)

SHELL := /bin/bash
.SHELLFLAGS := -o pipefail -c
CARGO ?= cargo
PY ?= python3
ROOT := ../..
R := $(ROOT)/research/yamlguard
MUTANTS ?= 300000
FULL_MUTANTS ?= 5000000

.PHONY: verify verify-full hygiene wasm test oracles record survey readers drift mutants

verify: hygiene wasm test

hygiene:
	@grep -qx '#!\[no_std\]' src/lib.rs || { echo 'yamlguard: src/lib.rs is not #![no_std]'; exit 1; }
	@grep -qx '#!\[forbid(unsafe_code)\]' src/lib.rs || { echo 'yamlguard: missing #![forbid(unsafe_code)]'; exit 1; }
	@! grep -rnw unsafe src --include=*.rs | grep -v 'forbid(unsafe_code)' || { echo 'yamlguard: unsafe in src/'; exit 1; }
	@echo 'yamlguard: no_std, forbid(unsafe_code), no unsafe blocks'

wasm:
	$(CARGO) build -q -p yamlguard --lib --no-default-features --target wasm32-unknown-unknown
	@echo 'yamlguard: wasm32-unknown-unknown no_std build ok'

LOG := $(ROOT)/target/yamlguard-test.log
test:
	@mkdir -p $(ROOT)/target
	YAMLGUARD_MUTANTS=$(MUTANTS) $(CARGO) test -q --release -p yamlguard -- --nocapture > $(LOG) 2>&1 || { tail -60 $(LOG); exit 1; }
	@grep -oE '(suite|differential|properties|limits|reader models|node readings): .*' $(LOG)
	@grep -qE 'suite: yaml-test-suite data-2022-01-17: 402 cases \(308 valid, 94 error\), 0 mismatches' $(LOG) || { echo 'yamlguard: suite summary missing'; exit 1; }
	@grep -qE 'suite: yaml-test-suite in.json: 279 cases, 0 mismatches' $(LOG) || { echo 'yamlguard: in.json summary missing'; exit 1; }
	@grep -qE 'suite: 1582 vendored files match MANIFEST, 0 problems' $(LOG) || { echo 'yamlguard: manifest summary missing'; exit 1; }
	@grep -qE 'differential: 3000 mutants; .*, 0 problems' $(LOG) || { echo 'yamlguard: differential summary missing'; exit 1; }
	@grep -qE 'properties: [0-9]+ inputs .*; 0 violations' $(LOG) || { echo 'yamlguard: property summary missing'; exit 1; }
	@grep -qE 'reader models: 49452 \(case, reader\) results checked, 49449 match the real library, 3 reviewed exceptions, 0 mismatches' $(LOG) || { echo 'yamlguard: reader model summary missing'; exit 1; }
	@grep -qE 'node readings: [0-9]+ \(case, reader\) results checked, 0 mismatches' $(LOG) || { echo 'yamlguard: node reading summary missing'; exit 1; }

verify-full: verify oracles record survey readers drift mutants

oracles:
	$(R)/oracles/install.sh

record:
	$(CARGO) build -q --release -p yamlguard
	$(PY) $(R)/diff/record.py --check

survey:
	$(CARGO) build -q --release -p yamlguard
	$(PY) $(R)/diff/survey.py

readers:
	$(R)/readers/install.sh
	$(PY) -I $(R)/readers/record.py --check

drift:
	$(ROOT)/scripts/oracle-drift.sh yamlguard

mutants:
	YAMLGUARD_MUTANTS=$(FULL_MUTANTS) $(CARGO) test -q --release -p yamlguard --test properties -- --nocapture 2>&1 | grep -E '^\.?properties: ' | sed 's/^\.//'
