# rostermodel gates. Run from the repository root as `make verify.rostermodel`, or here as `make verify`.
#
#   make verify       quick gate (no network; about 10 s on 4 vCPU from a warm build):
#     hygiene         no_std, forbid(unsafe_code), no `unsafe` in src/
#                     (zero external dependencies is checked by the root Makefile; satkit is a
#                     dev-dependency used only by the tests to solve encodings)
#     nostd, wasm     the library builds without std, and for wasm32-unknown-unknown
#     test            cargo test --release:
#                     - random: 20,000 random small models, MaxSAT optimum of the encoding =
#                       brute-force minimum of the independent checker over every roster, no
#                       roster <=> hard UNSAT, solver roster checked; 40,000 pinned random
#                       rosters whose lowest and highest encoding cost both equal the checker's;
#                       capacity bound <= real shortfall; 300 medium models solver cost = checker
#                     - fixtures: every rule kind positive and negative, exact messages
#                     - p13: encoding smaller than the probe CNF (79,050 vars, 159,641 clauses),
#                       solved and checked; understaffed month: capacity 620/575/45, MaxSAT roster
#                       in 4 s, solver cost = checker cost
#                     - oracle: 400 committed cases scored by the Python checker (oracle.py)
#                     - fuzz: 160,000 mutated model JSON documents, rosters, solver bits
#                     - cli, doc and unit tests
#   make verify-full  verify + the committed oracle corpus re-derived byte for byte (drift),
#                     a fresh 5,000-case Python oracle corpus, and the mutation run (13 planted
#                     encoder bugs, each must fail the random gate; about 2 minutes)
SHELL := /bin/bash
CARGO ?= cargo
PY ?= python3
ROOT := ../..
R := $(ROOT)/research/rostermodel
LOG := $(ROOT)/target/rostermodel-test.log
FRESH ?= /tmp/rostermodel-oracle-5k.jsonl
DRIFT ?= /tmp/rostermodel-oracle-400.jsonl

.PHONY: verify verify-full hygiene nostd wasm test oracle-drift oracle-fresh mutants

verify: hygiene nostd wasm test

hygiene:
	@grep -qx '#!\[no_std\]' src/lib.rs || { echo 'rostermodel: src/lib.rs is not #![no_std]'; exit 1; }
	@grep -qx '#!\[forbid(unsafe_code)\]' src/lib.rs || { echo 'rostermodel: missing #![forbid(unsafe_code)]'; exit 1; }
	@if grep -rnwE 'unsafe' src --include=*.rs | grep -v 'forbid(unsafe_code)'; then echo 'rostermodel: unsafe in src/'; exit 1; fi
	@echo 'rostermodel: no_std, forbid(unsafe_code), no unsafe blocks'

nostd:
	$(CARGO) build -q -p rostermodel --lib --no-default-features

wasm:
	$(CARGO) build -q -p rostermodel --lib --no-default-features --target wasm32-unknown-unknown
	@echo 'rostermodel: wasm32-unknown-unknown no_std build ok'

test:
	@mkdir -p $(ROOT)/target
	$(CARGO) test -q --release -p rostermodel -- --nocapture > $(LOG) 2>&1 || { tail -60 $(LOG); exit 1; }
	@grep -oE '(random vs brute force \([a-d]\)|random medium|roster p13|roster understaffed|oracle|fuzz|cli): .*' $(LOG) | sed 's/^/rostermodel: /'
	@grep -E '^test result' $(LOG) | awk '{p+=$$4; f+=$$6} END {print "rostermodel: " p " tests passed, " f " failed"}'

verify-full: verify oracle-drift oracle-fresh mutants

oracle-drift:
	$(PY) $(R)/oracle.py gen --cases 400 --seed 1 --out $(DRIFT)
	cmp $(DRIFT) tests/data/oracle-400.jsonl
	$(PY) $(R)/oracle.py check tests/data/oracle-400.jsonl

oracle-fresh:
	$(PY) $(R)/oracle.py gen --cases 5000 --seed 2 --out $(FRESH)
	@ROSTERMODEL_ORACLE=$(FRESH) $(CARGO) test -q --release -p rostermodel --test oracle fresh_corpus -- --nocapture 2>&1 | grep -E 'oracle: |panicked|FAILED' ; test $${PIPESTATUS[0]} -eq 0

mutants:
	$(PY) $(R)/mutants.py
