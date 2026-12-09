# surveystat gate. Run from the repository root as `make verify.surveystat`, or
# here as `make verify`.
#
# verify (quick, no network; about 40 s cold, 15 s warm on 4 vCPU):
#   hygiene   no_std + alloc, forbid(unsafe_code), no `unsafe` in src/
#   nostd     the library builds without std
#   wasm      the library builds for wasm32-unknown-unknown
#   test      cargo test --release:
#             - fixtures: 4 committed surveys (research/surveystat/gen.py, seed 30)
#               against the figures pandas gave for them (tests/data/pandas.json):
#               kinds, answered and empty, counts, checkbox choices and typed 기타,
#               months, mean, sd, median, free answers
#             - checkbox: 60 questions with 9 options holding commas, typed 기타 in
#               half: learned options and pasted lists split every answer right
#             - given lists and typed answers, settings (forced kinds, scales,
#               reversed scores, JSON settings), grid tables, cross tables
#             - export shapes: hand-made files in Google's CSV download shape and
#               a Naver Form sheet's shape
#             - robustness: 3,000 junk tables, no panic, JSON parses; the CLI
#   oracle    with python3 + pandas (skipped with a note otherwise):
#             - research/surveystat/gen.py writes 30 surveys (seed 30); the
#               committed fixtures and tests/data/pandas.json must be what it and
#               pandas give today (drift check)
#             - research/surveystat/oracle.py: every survey through the CLI twice
#               (options learned, then pasted with --options), with a cross table
#               by the group question: kinds = truth, every count and share =
#               pandas and exact fractions, means = the f64 nearest the exact mean
#               (pandas within 1e-12), sd, median, min, max = pandas
#             - the same on 10 surveys with a fresh random seed
#             - research/surveystat/p30_kinds.py: P30's own 30 surveys, kinds 380/380
#
# verify-full: verify + the oracle on 5 fresh seeds x 30 surveys.

SHELL := /bin/bash
CARGO ?= cargo
PY ?= python3
ROOT := ../..
R := $(ROOT)/research/surveystat
T := $(ROOT)/target/surveystat-gate
BIN := $(ROOT)/target/release/surveystat
FIX := form00.csv form01.csv form04.csv form06.csv
PANDAS := $(shell $(PY) -c 'import pandas' 2>/dev/null && echo yes)

.PHONY: verify verify-full hygiene nostd wasm test oracle oracle-full bin

verify: hygiene nostd wasm test oracle

hygiene:
	@grep -qx '#!\[no_std\]' src/lib.rs || { echo 'surveystat: src/lib.rs is not #![no_std]'; exit 1; }
	@grep -qx '#!\[forbid(unsafe_code)\]' src/lib.rs || { echo 'surveystat: missing #![forbid(unsafe_code)]'; exit 1; }
	@if grep -rnw unsafe src --include=*.rs | grep -v 'forbid(unsafe_code)'; then echo 'surveystat: unsafe in src/'; exit 1; fi
	@echo 'surveystat: no_std, forbid(unsafe_code), no unsafe blocks'

nostd:
	$(CARGO) build -q -p surveystat --lib --no-default-features

wasm:
	$(CARGO) build -q -p surveystat --lib --no-default-features --target wasm32-unknown-unknown
	@echo 'surveystat: wasm32-unknown-unknown no_std build ok'

test:
	@rm -rf $(T) && mkdir -p $(T)
	$(CARGO) test -q --release -p surveystat -- --nocapture --test-threads 4 > $(T)/test.log 2>&1 || { tail -60 $(T)/test.log; exit 1; }
	@grep -oE '(fixtures|checkbox|settings|export shapes|robustness|cli): .*' $(T)/test.log | sed 's/^/surveystat: /'
	@grep -E '^test result' $(T)/test.log | awk '{p+=$$4; f+=$$6} END {print "surveystat: " p " tests passed, " f " failed"}'

bin:
	$(CARGO) build -q --release -p surveystat --bin surveystat

ifeq ($(PANDAS),yes)
oracle: bin
	@rm -rf $(T)/gen $(T)/fresh $(T)/p30 && mkdir -p $(T)
	@$(PY) -I $(R)/gen.py $(T)/gen 30 30 | sed 's/^surveystat: /surveystat: gen: /'
	@for f in $(FIX); do cmp -s $(T)/gen/$$f tests/data/$$f || { echo "surveystat: tests/data/$$f drifted from research/surveystat/gen.py"; exit 1; }; done
	@$(PY) -I $(R)/oracle.py $(BIN) $(T)/gen --record $(T)/pandas.json $(FIX)
	@cmp -s $(T)/pandas.json tests/data/pandas.json || { echo 'surveystat: tests/data/pandas.json drifted from what pandas gives today'; exit 1; }
	@seed=$$RANDOM$$RANDOM; $(PY) -I $(R)/gen.py $(T)/fresh 10 $$seed > /dev/null && \
	  $(PY) -I $(R)/oracle.py $(BIN) $(T)/fresh | sed "s/^surveystat oracle: /surveystat oracle (seed $$seed): /"
	@mkdir -p $(T)/p30 && cd $(T)/p30 && $(PY) -I $(abspath $(R))/p30_kinds.py $(abspath $(ROOT))/research/nondev/probes10/p30_survey.py $(abspath $(BIN)) $(abspath $(T))/p30/out | sed 's/^/surveystat: /'

oracle-full: bin
	@for i in 1 2 3 4 5; do seed=$$RANDOM$$RANDOM; rm -rf $(T)/full; \
	  $(PY) -I $(R)/gen.py $(T)/full 30 $$seed > /dev/null && \
	  $(PY) -I $(R)/oracle.py $(BIN) $(T)/full | sed "s/^surveystat oracle: /surveystat oracle (seed $$seed): /" || exit 1; done
else
oracle:
	@echo 'surveystat: python3 with pandas not found: pandas oracle skipped (cargo test still checks the recorded figures)'

oracle-full: oracle
endif

verify-full: verify oracle-full
