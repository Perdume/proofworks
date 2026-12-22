# treeflat gate. Run from the repository root as `make verify.treeflat`, or
# here as `make verify`.
#
# verify (quick, no network; about a minute on 4 vCPU from a cold build):
#   hygiene   no_std + alloc, forbid(unsafe_code), no `unsafe` in src/
#             (zero external dependencies is checked by the root Makefile)
#   nostd     the library builds without std
#   wasm      the library builds for wasm32-unknown-unknown without std
#   test      cargo test --release:
#             - fixtures: 61 answers in the shapes public data APIs send
#               (data.go.kr JSON and XML, one result as an object, no result
#               as "", gateway and plain-text errors, Seoul and odcloud
#               shapes, values beside the list, EUC-KR, BOM and UTF-16
#               files, HTML pages, broken and too deep files) give exactly the
#               reviewed reports in
#               tests/data/*/*.expected (every check about one answer shown by
#               some file); pages of one request merge into one table, and
#               pages missing or given twice are reported list by list
#             - oracle: treeflat reads the committed corpus (the answers and
#               200 random ones) exactly as Python's json + ElementTree read
#               it (tests/data/oracle/python.txt), in three array modes; every
#               number and string of 1,500+ JSON documents is the one
#               jsonguard (another reader in this workspace) sees
#             - roundtrip: 3,000 random record lists written as JSON and as
#               XML read back cell for cell; paths print and read back;
#               written numbers normalize; TSV and CSV read back; pages merge
#             - robustness: 40,000 random and mutated inputs without a panic,
#               findings ordered and capped, JSON one line; a million levels
#               of nesting refused without a stack overflow; linear time on
#               16 MB inputs (records, long strings, wide objects, arrays
#               everywhere, dotted keys, entities, --explode, --join)
#             - cli: flat, inspect, checks, standard input, exit codes
#
# verify-full (needs python3 with venv and pip; network on the first run):
#   oracle    research/treeflat/compare.sh: the Python oracle re-reads the
#             committed corpus byte for byte, both readers agree on 300 fresh
#             answers from each writer and 300 in no known shape, and
#             pandas.json_normalize (pinned in
#             research/treeflat/requirements.txt) flattens the same cells
#   deep      a million fuzz inputs and 30,000 round-trip answers

SHELL := /bin/bash
CARGO ?= cargo
ROOT := ../..
R := $(ROOT)/research/treeflat
LOG := $(ROOT)/target/treeflat-test.log

.PHONY: verify verify-full hygiene nostd wasm test oracle deep fixtures

verify: hygiene nostd wasm test

hygiene:
	@grep -qx '#!\[no_std\]' src/lib.rs || { echo 'treeflat: src/lib.rs is not #![no_std]'; exit 1; }
	@grep -qx '#!\[forbid(unsafe_code)\]' src/lib.rs || { echo 'treeflat: missing #![forbid(unsafe_code)]'; exit 1; }
	@if grep -rnwE 'unsafe' src --include=*.rs | grep -v 'forbid(unsafe_code)'; then echo 'treeflat: unsafe in src/'; exit 1; fi
	@echo 'treeflat: no_std, forbid(unsafe_code), no unsafe blocks'

nostd:
	$(CARGO) build -q -p treeflat --lib --no-default-features

wasm:
	$(CARGO) build -q -p treeflat --lib --no-default-features --target wasm32-unknown-unknown
	@echo 'treeflat: wasm32-unknown-unknown no_std build ok'

test:
	@mkdir -p $(ROOT)/target
	$(CARGO) test -q --release -p treeflat -- --nocapture --test-threads 4 > $(LOG) 2>&1 || { tail -60 $(LOG); exit 1; }
	@grep -oE '(fixtures|oracle|roundtrip|robustness|linear time|cli): .*' $(LOG) | sed 's/^/treeflat: /'
	@grep -E '^test result' $(LOG) | awk '{p+=$$4; f+=$$6} END {print "treeflat: " p " tests passed, " f " failed"}'

verify-full: verify oracle deep

oracle:
	@command -v python3 >/dev/null || { echo 'treeflat: python3 missing, oracle skipped'; exit 0; }
	@bash $(R)/compare.sh 300

deep:
	TREEFLAT_FUZZ=1000000 TREEFLAT_SEEDS=30000 $(CARGO) test -q --release -p treeflat --test robustness --test props -- --nocapture 2>&1 | grep -oE '(robustness|roundtrip): .*|panicked.*' | sed 's/^/treeflat: /'; test $${PIPESTATUS[0]} -eq 0

# Rewrites the committed fixture files (shows where they come from): the
# inputs, the oracle's reading of the corpus (tests/data/oracle/python.txt),
# then the reports in tests/data/*/*.expected (review them before committing).
fixtures:
	python3 -I -B $(R)/make_fixtures.py tests/data
	TREEFLAT_BLESS=1 $(CARGO) test -q --release -p treeflat --test fixtures
