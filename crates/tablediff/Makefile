# tablediff gates. Run from the repository root as `make verify.tablediff`, or here as `make verify`.
#
#   make verify       quick gate (no network, about 25 s on 4 vCPU from a cold build):
#     hygiene         no_std, forbid(unsafe_code), no `unsafe` in src/
#                     (zero external dependencies is checked by the root Makefile)
#     nostd, wasm     the library builds without std, and for wasm32-unknown-unknown
#     test            cargo test --release:
#                     - properties: 6,000 random table pairs (duplicate and blank keys, reordered,
#                       renamed, added and dropped columns, moved rows, values equal only after
#                       normalization): apply(diff(a, b), a) == b for keyed and unkeyed diffs, in
#                       order and ignoring order, exactly or up to the normalization; every row
#                       accounted for once, changes real, moved rows minimal, duplicate and blank
#                       keys right; 2,000 merges: rows = input - duplicates - skipped, header
#                       alignment lossless
#                     - oracle: keyed diff equal to pandas merge(indicator=True) + cell comparison
#                       on the committed 500-case corpus (tests/data/oracle-500.txt)
#                     - perf: 50,000 x 8 keyed diff faster than the 93 ms Python probe
#                     - examples, cli, unit tests
#   make verify-full  verify + a fresh 10,000-case pandas corpus, the committed corpus re-derived
#                     byte for byte (oracle drift), 500,000 x 8 timing against 50,000, and the
#                     Python baseline re-measured (research/tablediff/bench_p8.py)
SHELL := /bin/bash
CARGO ?= cargo
PY ?= python3
ROOT := ../..
R := $(ROOT)/research/tablediff
LOG := $(ROOT)/target/tablediff-test.log
FRESH ?= /tmp/tablediff-oracle-10k.txt

.PHONY: verify verify-full hygiene nostd wasm test oracle-check oracle-fresh perf-big baseline

verify: hygiene nostd wasm test

hygiene:
	@grep -qx '#!\[no_std\]' src/lib.rs || { echo 'tablediff: src/lib.rs is not #![no_std]'; exit 1; }
	@grep -qx '#!\[forbid(unsafe_code)\]' src/lib.rs || { echo 'tablediff: missing #![forbid(unsafe_code)]'; exit 1; }
	@if grep -rnwE 'unsafe' src --include=*.rs | grep -v 'forbid(unsafe_code)'; then echo 'tablediff: unsafe in src/'; exit 1; fi
	@echo 'tablediff: no_std, forbid(unsafe_code), no unsafe blocks'

nostd:
	$(CARGO) build -q -p tablediff --lib --no-default-features

wasm:
	$(CARGO) build -q -p tablediff --lib --no-default-features --target wasm32-unknown-unknown
	@echo 'tablediff: wasm32-unknown-unknown no_std build ok'

test:
	@mkdir -p $(ROOT)/target
	$(CARGO) test -q --release -p tablediff -- --nocapture --test-threads 4 > $(LOG) 2>&1 || { tail -60 $(LOG); exit 1; }
	@grep -oE '(properties|oracle|perf): .*' $(LOG)
	@grep -E '^test result' $(LOG) | awk '{p+=$$4; f+=$$6} END {print "tablediff: " p " tests passed, " f " failed"}'

verify-full: verify oracle-check oracle-fresh perf-big baseline

oracle-check:
	$(PY) $(R)/oracle.py check tests/data/oracle-500.txt --cases 500 --seed 1

oracle-fresh:
	$(PY) $(R)/oracle.py gen --cases 10000 --seed 2 --out $(FRESH)
	@TABLEDIFF_ORACLE=$(FRESH) $(CARGO) test -q --release -p tablediff --test oracle fresh_corpus -- --nocapture 2>&1 | grep -E 'oracle: |panicked|FAILED' ; test $${PIPESTATUS[0]} -eq 0

perf-big:
	@TABLEDIFF_PERF_BIG=1 $(CARGO) test -q --release -p tablediff --test perf -- --nocapture --test-threads 1 2>&1 | grep -E 'perf: |panicked|FAILED' ; test $${PIPESTATUS[0]} -eq 0

baseline:
	$(PY) $(R)/bench_p8.py 50000 500000
