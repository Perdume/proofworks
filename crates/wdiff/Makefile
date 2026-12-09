# wdiff gates. Run from the repository root as `make verify.wdiff`, or here as `make verify`.
#
#   make verify       quick gate (no network, about 25 s on 4 vCPU from a cold build):
#     hygiene         no_std, forbid(unsafe_code), no `unsafe` in src/
#                     (zero external dependencies is checked by the root Makefile)
#     nostd, wasm     the library builds without std, and for wasm32-unknown-unknown
#     test            cargo test --release:
#                     - properties: 3,000 random revisions of contract-like documents and 1,500 of
#                       the p10 probe's templated clauses (word insertions, deletions and
#                       replacements, changed amounts, dates, periods, ratios, clause numbers and
#                       counts, inserted and deleted paragraphs, moved paragraphs with and
#                       without edits, spacing-only changes): apply(diff(a, b), a) == b with
#                       every change kept; hunks sorted, disjoint, text between them equal; the
#                       defaults = the exact diff minus spacing changes; recall 100% (every edit
#                       is inside a reported hunk, a changed number gets its class, every moved
#                       paragraph is a move); precision (every hunk matches an edit); 300
#                       re-wrapped paragraphs equal with ignore_line_breaks
#                     - classify: 75 fixtures (금액, 날짜, 기간, 비율, 조항, 숫자, 글자, 표기, 띄어쓰기)
#                     - examples: the p10 probe (3 hunks, their classes and lines), README cases
#                     - fuzz: 20,000 random text pairs of tricky characters x 6 option sets
#                     - perf: 100 pages (180,000 characters) with 60 edits and 5 moves, 400 pages
#                       (near-linear growth), 7 adversarial inputs, each under a bound
#                     - cli, unit and doc tests
#   make verify-full  verify + the p10 probe re-run from its own Python code through the
#                     command line tool (and Python difflib timed), 3,000 random revisions
#                     replayed in Python on the JSON's UTF-16 offsets (what the browser app reads),
#                     300,000 fuzz cases, 1,000 pages
SHELL := /bin/bash
CARGO ?= cargo
PY ?= python3
ROOT := ../..
R := $(ROOT)/research/wdiff
LOG := $(ROOT)/target/wdiff-test.log
BIN := $(ROOT)/target/release/wdiff

.PHONY: verify verify-full hygiene nostd wasm test p10 json fuzz-big perf-big

verify: hygiene nostd wasm test

hygiene:
	@grep -qx '#!\[no_std\]' src/lib.rs || { echo 'wdiff: src/lib.rs is not #![no_std]'; exit 1; }
	@grep -qx '#!\[forbid(unsafe_code)\]' src/lib.rs || { echo 'wdiff: missing #![forbid(unsafe_code)]'; exit 1; }
	@if grep -rnwE 'unsafe' src --include=*.rs | grep -v 'forbid(unsafe_code)'; then echo 'wdiff: unsafe in src/'; exit 1; fi
	@echo 'wdiff: no_std, forbid(unsafe_code), no unsafe blocks'

nostd:
	$(CARGO) build -q -p wdiff --lib --no-default-features

wasm:
	$(CARGO) build -q -p wdiff --lib --no-default-features --target wasm32-unknown-unknown
	@echo 'wdiff: wasm32-unknown-unknown no_std build ok'

test:
	@mkdir -p $(ROOT)/target
	$(CARGO) test -q --release -p wdiff -- --nocapture --test-threads 4 > $(LOG) 2>&1 || { tail -60 $(LOG); exit 1; }
	@grep -oE '(properties|classify|examples|fuzz|perf|cli): .*' $(LOG)
	@grep -E '^test result' $(LOG) | awk '{p+=$$4; f+=$$6} END {print "wdiff: " p " tests passed, " f " failed"}'

verify-full: verify p10 json fuzz-big perf-big

p10:
	$(CARGO) build -q --release -p wdiff
	$(PY) $(R)/p10_check.py $(BIN)

json:
	$(CARGO) build -q --release -p wdiff
	$(PY) $(R)/json_check.py $(BIN) 3000 1

fuzz-big:
	@WDIFF_FUZZ=300000 $(CARGO) test -q --release -p wdiff --test fuzz -- --nocapture 2>&1 | grep -E 'fuzz: |panicked|FAILED' ; test $${PIPESTATUS[0]} -eq 0

perf-big:
	@WDIFF_PERF_BIG=1 $(CARGO) test -q --release -p wdiff --test perf -- --nocapture --test-threads 1 2>&1 | grep -E 'perf: |panicked|FAILED' ; test $${PIPESTATUS[0]} -eq 0
