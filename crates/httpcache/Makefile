# httpcache gates (agent-tools SELECTION-3.md §2 HC1). Run from the repository
# root as `make verify.httpcache`, or here as `make verify`.
#
# verify (quick, no network, no browser; ~15 s from a cold build):
#   hygiene   no_std + alloc, forbid(unsafe_code), no `unsafe` in src/
#             (zero external dependencies is checked by the root Makefile)
#   wasm      the library builds for wasm32-unknown-unknown without std
#   test      cargo test --release:
#             - oracle: every corpus scenario (tests/data/corpus.jsonl)
#               under the http-cache-semantics model equals the committed
#               record of http-cache-semantics 4.3.0 itself (tests/data/hcs.jsonl):
#               storable, maxAge, age, stale, timeToLive, evaluateRequest and
#               revalidatedPolicy, number for number
#             - divergence: each of the model's quirks is needed by at least
#               one scenario, every RFC/library difference is explained by a
#               named quirk, and the counts equal tests/data/divergences.tsv
#             - chromium: the representative cases Chromium ran
#               (tests/data/chromium.jsonl) agree with the RFC verdict
#             - rfc, lint, cli and unit tests
#
# verify-full (needs node and npm ci of research/httpcache/oracle, plus
# Playwright's Chromium for the browser cases; ~1 min):
#   oracle    regenerate the corpus and re-run the library on it: both files
#             must come out byte for byte (same as `make oracle-drift.httpcache`)
#   fresh     FRESH new random scenarios (seed SEED) through the library: the
#             model must agree on every one
#   chromium  re-run the browser cases in Chromium: same record
#
# record (not a gate): regenerate corpus, records and divergences.tsv after a
# deliberate change.

SHELL := /bin/bash
.SHELLFLAGS := -o pipefail -c
CARGO ?= cargo
PY ?= python3
NODE ?= node
ROOT := ../..
R := $(ROOT)/research/httpcache/oracle
C := $(ROOT)/research/httpcache/chromium
D := tests/data
LOG := $(ROOT)/target/httpcache-test.log
TMP := $(or $(TMPDIR),/tmp)/httpcache-verify
SEED ?= 2
FRESH ?= 20000

.PHONY: verify verify-full hygiene wasm test setup oracle fresh chromium record

verify: hygiene wasm test
	@echo "httpcache: all quick gates passed"

hygiene:
	@grep -qx '#!\[no_std\]' src/lib.rs || { echo 'httpcache: src/lib.rs is not #![no_std]'; exit 1; }
	@grep -qx '#!\[forbid(unsafe_code)\]' src/lib.rs || { echo 'httpcache: missing #![forbid(unsafe_code)]'; exit 1; }
	@! grep -rnw unsafe src --include=*.rs | grep -v 'forbid(unsafe_code)' || { echo 'httpcache: unsafe in src/'; exit 1; }
	@echo 'httpcache: no_std, forbid(unsafe_code), no unsafe blocks'

wasm:
	$(CARGO) build -q -p httpcache --lib --no-default-features --target wasm32-unknown-unknown
	@echo 'httpcache: wasm32-unknown-unknown no_std build ok'

test:
	@mkdir -p $(ROOT)/target
	$(CARGO) test -q --release -p httpcache -- --nocapture > $(LOG) 2>&1 || { tail -60 $(LOG); exit 1; }
	@grep -oE '(oracle|divergence|chromium|rfc): [0-9].*' $(LOG)
	@grep -E '^test result' $(LOG) | awk '{p+=$$4; f+=$$6} END {print "httpcache: " p " tests passed, " f " failed"}'

setup:
	@cd $(R) && { [ -d node_modules/http-cache-semantics ] || npm ci --ignore-scripts --no-audit --no-fund --loglevel=error; }

verify-full: verify setup oracle fresh chromium

oracle:
	@mkdir -p $(TMP)
	cd $(R) && $(PY) -I gen.py $(TMP)/corpus.jsonl
	@cmp -s $(TMP)/corpus.jsonl $(D)/corpus.jsonl || { echo 'httpcache: gen.py no longer produces tests/data/corpus.jsonl (make record)'; exit 1; }
	cd $(R) && TZ=UTC $(NODE) run.js $(TMP)/corpus.jsonl $(TMP)/hcs.jsonl
	@cmp -s $(TMP)/hcs.jsonl $(D)/hcs.jsonl || { diff $(D)/hcs.jsonl $(TMP)/hcs.jsonl | head -10; echo 'httpcache: http-cache-semantics no longer produces the committed record'; exit 1; }
	@echo "httpcache: http-cache-semantics re-ran $$(wc -l < $(D)/corpus.jsonl) scenarios; record identical"

fresh:
	@mkdir -p $(TMP)
	cd $(R) && $(PY) -I gen.py $(TMP)/fresh.jsonl $(SEED) $(FRESH)
	cd $(R) && TZ=UTC $(NODE) run.js $(TMP)/fresh.jsonl $(TMP)/fresh-rec.jsonl
	HTTPCACHE_CORPUS=$(TMP)/fresh.jsonl HTTPCACHE_RECORD=$(TMP)/fresh-rec.jsonl \
	  $(CARGO) test -q --release -p httpcache --test oracle -- --nocapture 2>&1 | grep -oE '(oracle: [0-9].*|mismatches.*|test result.*)'

chromium:
	@mkdir -p $(TMP)
	@cd $(C) && { [ -d node_modules/playwright ] || npm ci --ignore-scripts --no-audit --no-fund --loglevel=error; }
	cd $(C) && $(PY) -I cases.py $(TMP)/chromium-cases.jsonl
	@cmp -s $(TMP)/chromium-cases.jsonl $(D)/chromium-cases.jsonl || { echo 'httpcache: cases.py no longer produces tests/data/chromium-cases.jsonl (make record)'; exit 1; }
	cd $(C) && $(NODE) run.mjs $(CURDIR)/$(D)/chromium-cases.jsonl $(TMP)/chromium.jsonl
	@cmp -s $(TMP)/chromium.jsonl $(D)/chromium.jsonl || { diff $(D)/chromium.jsonl $(TMP)/chromium.jsonl | head -20; echo 'httpcache: Chromium no longer produces the committed record'; exit 1; }
	@echo "httpcache: Chromium re-ran $$(($$(wc -l < $(D)/chromium.jsonl) - 1)) cases; record identical"

record:
	cd $(R) && $(PY) -I gen.py $(CURDIR)/$(D)/corpus.jsonl
	cd $(R) && TZ=UTC $(NODE) run.js $(CURDIR)/$(D)/corpus.jsonl $(CURDIR)/$(D)/hcs.jsonl
	cd $(C) && $(PY) -I cases.py $(CURDIR)/$(D)/chromium-cases.jsonl
	cd $(C) && $(NODE) run.mjs $(CURDIR)/$(D)/chromium-cases.jsonl $(CURDIR)/$(D)/chromium.jsonl
	HTTPCACHE_WRITE_DIVERGENCES=1 $(CARGO) test -q --release -p httpcache --test oracle
