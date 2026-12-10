# simdoc gates. Run from the repository root as `make verify.simdoc`, or here as `make verify`.
#
#   make verify       quick gate (no network, no Python):
#     hygiene         no_std, forbid(unsafe_code), no `unsafe` in src/
#                     (zero external dependencies is checked by the root Makefile)
#     nostd, wasm     the library builds without std, and for wasm32-unknown-unknown
#     test            cargo test --release:
#                     - guarantee: 100,000 random document pairs with a planted passage of
#                       t..t+50 letters (t = w + k - 1 = 19), written differently on each side
#                       (spacing, punctuation, case, full width, Hangul as jamo, combining
#                       marks): every one found, on the right alignment; 10,000 more with other
#                       k and w; shorter passages counted
#                     - p25: the P25 probe's corpus (40 essays, 30 planted copies): all 23
#                       copies of 19+ letters found, the assignment excluded by k-grams (780
#                       pairs before, 24 after), the one unplanted pair marked "via" its chain
#                     - properties: 1,500 random corpora against a brute-force reference (every
#                       shared run of t+ letters outside excluded text inside the spans), spans
#                       mapped back to the original text, order of adding irrelevant
#                     - fuzz: 20,000 corpora of tricky characters (marks, jamo, emoji, controls)
#                       x random options: no panic, every invariant, valid JSON
#                     - perf: 200 essays x 5,000 characters and 6 adversarial corpora, each
#                       under a bound
#                     - cli, unit and doc tests
#     wasm-bench      the same 200 x 5,000 corpus in wasm32 under node: under 2 s
#   make verify-full  verify + the Python oracle (normalization of 50,000 random strings,
#                     P25 fingerprints and pair counts, research/simdoc/oracle.py), the
#                     Unicode tables and the P25 fixture re-derived byte for byte, 1,000,000
#                     guarantee trials, 300,000 fuzz cases, 1,000 essays
SHELL := /bin/bash
CARGO ?= cargo
PY ?= python3
ROOT := ../..
R := $(ROOT)/research/simdoc
LOG := $(ROOT)/target/simdoc-test.log
BIN := $(ROOT)/target/release/simdoc
WASM := $(abspath $(ROOT))/target/wasmbench

.PHONY: verify verify-full hygiene nostd wasm test wasm-bench oracle tables guarantee-big fuzz-big perf-big

verify: hygiene nostd wasm test wasm-bench

hygiene:
	@grep -qx '#!\[no_std\]' src/lib.rs || { echo 'simdoc: src/lib.rs is not #![no_std]'; exit 1; }
	@grep -qx '#!\[forbid(unsafe_code)\]' src/lib.rs || { echo 'simdoc: missing #![forbid(unsafe_code)]'; exit 1; }
	@if grep -rnwE 'unsafe' src --include=*.rs | grep -v 'forbid(unsafe_code)'; then echo 'simdoc: unsafe in src/'; exit 1; fi
	@echo 'simdoc: no_std, forbid(unsafe_code), no unsafe blocks'

nostd:
	$(CARGO) build -q -p simdoc --lib --no-default-features

wasm:
	$(CARGO) build -q -p simdoc --lib --no-default-features --target wasm32-unknown-unknown
	@echo 'simdoc: wasm32-unknown-unknown no_std build ok'

test:
	@mkdir -p $(ROOT)/target
	$(CARGO) test -q --release -p simdoc -- --nocapture --test-threads 4 > $(LOG) 2>&1 || { tail -60 $(LOG); exit 1; }
	@grep -oE '(guarantee|p25|properties|fuzz|perf|cli|examples): .*' $(LOG)
	@grep -E '^test result' $(LOG) | awk '{p+=$$4; f+=$$6} END {print "simdoc: " p " tests passed, " f " failed"}'

wasm-bench:
	@cd $(R)/wasmbench && CARGO_TARGET_DIR=$(WASM) $(CARGO) build -q --release --target wasm32-unknown-unknown
	@node $(R)/wasmbench/bench.mjs $(WASM)/wasm32-unknown-unknown/release/simdoc_wasmbench.wasm 200 5000 2000

verify-full: verify tables oracle guarantee-big fuzz-big perf-big

tables:
	@$(PY) $(R)/gen_tables.py --check src/tables.rs
	@$(PY) $(R)/p25_corpus.py --check tests/data/p25.tsv

oracle:
	$(CARGO) build -q --release -p simdoc
	$(PY) -I $(R)/oracle.py $(BIN) 50000

guarantee-big:
	@SIMDOC_GUARANTEE=1000000 $(CARGO) test -q --release -p simdoc --test guarantee guarantee -- --exact --nocapture 2>&1 | grep -E 'guarantee: |panicked|FAILED' ; test $${PIPESTATUS[0]} -eq 0

fuzz-big:
	@SIMDOC_FUZZ=300000 $(CARGO) test -q --release -p simdoc --test fuzz fuzz -- --exact --nocapture 2>&1 | grep -E 'fuzz: |panicked|FAILED' ; test $${PIPESTATUS[0]} -eq 0

perf-big:
	@SIMDOC_PERF_BIG=1 $(CARGO) test -q --release -p simdoc --test perf -- --nocapture --test-threads 1 2>&1 | grep -E 'perf: |panicked|FAILED' ; test $${PIPESTATUS[0]} -eq 0
