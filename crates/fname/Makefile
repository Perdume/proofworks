# fname gates. Run from the repository root as `make verify.fname`, or here as `make verify`.
#
#   make verify       quick gate (no network; about 20 s on 4 vCPU from a warm build, 45 s cold):
#     hygiene         no_std, forbid(unsafe_code), no `unsafe` in src/
#                     (zero external dependencies is checked by the root Makefile)
#     nostd, wasm     the library builds without std, and for wasm32-unknown-unknown
#     test            cargo test --release:
#                     - property: 100,000 random names (Hangul, NFD, emoji, combining marks,
#                       forbidden and control characters, device names, copy marks, long names)
#                       in ~2,100 random plans over the five targets: every new name valid,
#                       distinct and clear of existing names; the steps run on a model file
#                       system that ignores case and normalization and give exactly the planned
#                       names; the undo gives back every original byte for byte; shuffled input
#                       gives the same plan
#                     - cases: 68 hand-written name checks from Microsoft's, Apple's and Linux's
#                       documents (device names with extensions, `a.`, ...), 19 synthetic roster
#                       files (namesakes, 이민 in 이민수, number-only files) and their NFD forms,
#                       whole-folder plans (homework with a roster template, photos by date,
#                       cycles and chains, Mac names, fixes and conflicts, the CSV undo list)
#                     - api: 1,500 JSON requests planned, read back, run and undone; 30,000
#                       mutated requests without a panic; the command line tool
#     oracle          with python3: fname's Windows verdict for 76,920 names equals Python
#                     3.13's ntpath (os.path.isreserved); with node: NFC and NFD equal to Node's
#                     ICU 78 for every scalar value and 50,000 random strings
#   make verify-full  verify + the tables regenerated from the pinned Unicode 17.0.0 files
#                     (byte for byte), every line of NormalizationTest-17.0.0.txt, and the
#                     property test on 1,000,000 names with a fresh seed
SHELL := /bin/bash
CARGO ?= cargo
PY ?= python3
NODE ?= node
ROOT := ../..
R := $(ROOT)/research/fname
T := $(ROOT)/target/fname-gate
DATA ?= /tmp/fname-data

.PHONY: verify verify-full hygiene nostd wasm test oracle tables tables-check normtest property-full

verify: hygiene nostd wasm test oracle

hygiene:
	@grep -qx '#!\[no_std\]' src/lib.rs || { echo 'fname: src/lib.rs is not #![no_std]'; exit 1; }
	@grep -qx '#!\[forbid(unsafe_code)\]' src/lib.rs || { echo 'fname: missing #![forbid(unsafe_code)]'; exit 1; }
	@if grep -rnwE 'unsafe' src --include=*.rs | grep -v 'forbid(unsafe_code)'; then echo 'fname: unsafe in src/'; exit 1; fi
	@echo 'fname: no_std, forbid(unsafe_code), no unsafe blocks'

nostd:
	$(CARGO) build -q -p fname --lib --no-default-features

wasm:
	$(CARGO) build -q -p fname --lib --no-default-features --target wasm32-unknown-unknown
	@echo 'fname: wasm32-unknown-unknown no_std build ok'

test:
	@rm -rf $(T) && mkdir -p $(T)
	$(CARGO) test -q --release -p fname -- --nocapture > $(T)/test.log 2>&1 || { tail -60 $(T)/test.log; exit 1; }
	@grep -oE '(property|cases|api|fuzz|cli): .*' $(T)/test.log | sed 's/^/fname: /'
	@grep -E '^test result' $(T)/test.log | awk '{p+=$$4; f+=$$6} END {print "fname: " p " tests passed, " f " failed"}'

oracle:
	@mkdir -p $(T)
	@if command -v $(PY) >/dev/null; then \
	  FNAME_WIN_DUMP=$(abspath $(T))/win.jsonl $(CARGO) test -q --release -p fname --test oracle windows_dump -- --nocapture > $(T)/win.log 2>&1 || { cat $(T)/win.log; exit 1; }; \
	  $(PY) -I $(R)/oracle_win.py $(T)/win.jsonl | sed 's/^/fname: /'; \
	else echo 'fname: python3 not found, ntpath oracle skipped'; fi
	@if command -v $(NODE) >/dev/null; then \
	  $(NODE) $(R)/oracle_norm.mjs $(T)/norm.txt 50000 $$RANDOM | sed 's/^/fname: /'; \
	  FNAME_NODE_NORM=$(abspath $(T))/norm.txt $(CARGO) test -q --release -p fname --test oracle node_norm -- --nocapture 2>&1 | grep -E '^oracle: |panicked' | sed 's/^/fname: /'; test $${PIPESTATUS[0]} -eq 0; \
	else echo 'fname: node not found, ICU oracle skipped'; fi

verify-full: verify tables-check normtest property-full

tables:
	bash $(R)/fetch.sh $(DATA)
	$(PY) -I $(R)/gen_tables.py $(DATA) src/tables.rs

tables-check:
	bash $(R)/fetch.sh $(DATA)
	@mkdir -p $(T)
	$(PY) -I $(R)/gen_tables.py $(DATA) $(T)/tables.rs
	cmp $(T)/tables.rs src/tables.rs
	@echo 'fname: src/tables.rs regenerates byte for byte from the pinned Unicode 17.0.0 files'

normtest:
	bash $(R)/fetch.sh $(DATA)
	FNAME_NORMTEST=$(DATA)/NormalizationTest.txt $(CARGO) test -q --release -p fname --test oracle normalization_test -- --nocapture 2>&1 | grep -E '^oracle: |panicked' | sed 's/^/fname: /'; test $${PIPESTATUS[0]} -eq 0

property-full:
	FNAME_PROPERTY_NAMES=1000000 FNAME_SEED=$$RANDOM$$RANDOM $(CARGO) test -q --release -p fname --test property -- --nocapture 2>&1 | grep -E '^property: |panicked' | sed 's/^/fname: /'; test $${PIPESTATUS[0]} -eq 0
