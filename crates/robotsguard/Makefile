# robotsguard gate. Run from the repository root as `make verify.robotsguard`,
# or here as `make verify`.
#
# verify (quick, no network, no oracles):
#   hygiene      no_std + alloc, forbid(unsafe_code), no `unsafe` in src/
#                (zero external dependencies is checked by the root Makefile)
#   wasm         the library builds for wasm32-unknown-unknown without std
#   test         cargo test --release:
#                - oracle: Google's parser (parse events and verdicts) and the
#                  five CPython robotparser models agree with the recorded
#                  oracles on every case of tests/data/oracle.txt
#                  (google/robotstxt@22b355f; CPython 3.12.13, 3.13.13,
#                  3.13.18, 3.14.4, 3.14.6)
#                - lint: every lint id fires on an example and the models
#                  confirm what its message says
#                - cli, unit tests, doc tests
#
# verify-full (needs network the first time, git, cmake, a C++17 compiler,
# python3 = CPython 3.13.15+, and uv for the other interpreters):
#   oracles      build google/robotstxt at the pin, install the pinned CPythons
#   record       regenerate the corpus, rerun every oracle, and require the
#                committed tests/data/oracle.txt and src/pytables.rs byte for
#                byte (oracle drift)
#   deep         two more seeds at four times the size (about 220,000 queries)
#                through the real parsers and the models; nothing is committed
# Output files are overwritten on every run.

SHELL := /bin/bash
CARGO ?= cargo
PY ?= python3
ROOT := ../..
R := $(ROOT)/research/robotsguard
ORACLES ?= /tmp/robotsguard-oracles
GATE := /tmp/robotsguard-gate

.PHONY: verify verify-full hygiene wasm test oracles record deep

verify: hygiene wasm test

hygiene:
	@grep -qx '#!\[no_std\]' src/lib.rs || { echo 'robotsguard: src/lib.rs is not #![no_std]'; exit 1; }
	@grep -qx '#!\[forbid(unsafe_code)\]' src/lib.rs || { echo 'robotsguard: missing #![forbid(unsafe_code)]'; exit 1; }
	@! grep -rnw unsafe src --include=*.rs || { echo 'robotsguard: unsafe in src/'; exit 1; }
	@echo 'robotsguard: no_std, forbid(unsafe_code), no unsafe blocks'

wasm:
	$(CARGO) build -q -p robotsguard --lib --no-default-features --target wasm32-unknown-unknown
	@echo 'robotsguard: wasm32-unknown-unknown no_std build ok'

LOG := $(ROOT)/target/robotsguard-test.log
test:
	@mkdir -p $(ROOT)/target
	$(CARGO) test -q --release -p robotsguard -- --nocapture > $(LOG) 2>&1 || { tail -60 $(LOG); exit 1; }
	@grep -oE '^[.i]*oracle: .*' $(LOG) | sed -E 's/^[.i]*//'
	@echo "robotsguard: $$(grep -oE '^test result: ok\. [0-9]+ passed' $(LOG) | awk '{s+=$$4} END {print s}') tests passed"

verify-full: verify oracles record deep

oracles:
	@mkdir -p $(GATE)
	$(R)/oracle/build.sh $(ORACLES) | tail -1 > $(GATE)/gprobe
	$(R)/oracle/pythons.sh >/dev/null
	@echo "robotsguard: oracles ready ($$(cat $(GATE)/gprobe))"

record: oracles
	@mkdir -p $(GATE)/record
	$(PY) -I $(R)/gen_cases.py $(GATE)/record/cases.txt
	$(PY) -I $(R)/oracle/run.py $(GATE)/record/cases.txt $(GATE)/record/run.out --gprobe $$(cat $(GATE)/gprobe)
	$(PY) -I $(R)/record.py $(GATE)/record/run.out $(GATE)/record/oracle.txt
	$(PY) -I $(R)/gen_tables.py $(GATE)/record/pytables.rs
	@cmp -s $(GATE)/record/oracle.txt tests/data/oracle.txt \
	  || { echo 'robotsguard: the oracles no longer reproduce tests/data/oracle.txt (oracle drift?)'; exit 1; }
	@cmp -s $(GATE)/record/pytables.rs src/pytables.rs \
	  || { echo 'robotsguard: gen_tables.py no longer reproduces src/pytables.rs'; exit 1; }
	@echo "robotsguard: the pinned oracles reproduce tests/data/oracle.txt and src/pytables.rs byte for byte"

deep: oracles
	@mkdir -p $(GATE)/deep
	@for seed in 7 8; do \
	  $(PY) -I $(R)/gen_cases.py $(GATE)/deep/cases-$$seed.txt --seed $$seed --scale 4 >/dev/null || exit 1; \
	  $(PY) -I $(R)/oracle/run.py $(GATE)/deep/cases-$$seed.txt $(GATE)/deep/run-$$seed.out --gprobe $$(cat $(GATE)/gprobe) >/dev/null || exit 1; \
	  ROBOTSGUARD_ORACLE=$(GATE)/deep/run-$$seed.out $(CARGO) test -q --release -p robotsguard --test oracle -- --nocapture \
	    > $(GATE)/deep/test-$$seed.log 2>&1 || { tail -40 $(GATE)/deep/test-$$seed.log; exit 1; }; \
	  grep -oE 'oracle: .*' $(GATE)/deep/test-$$seed.log | sed -E "s/^oracle:/deep[seed $$seed]:/"; \
	done
