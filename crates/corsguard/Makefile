# corsguard gates (SELECTION-2.md §4 C1). Run from the repository root as
# `make verify.corsguard`, or here as `make verify`.
#
# verify (quick, no network, no browser; ~15 s from a cold build):
#   hygiene   no_std + alloc, forbid(unsafe_code), no `unsafe` in src/
#             (zero external dependencies is checked by the root Makefile)
#   wasm      the library builds for wasm32-unknown-unknown without std
#   test      cargo test --release:
#             - oracle: all 3,441 corpus cases equal the committed Chromium
#               158 record (requests sent with Origin / Access-Control-Request-*
#               values, header values the server received, outcome, readable
#               header names, the console message byte for byte)
#             - fixes: a server sending exactly what `requirements()` asks for
#               makes every valid cross-origin request readable; applying the
#               printed fixes to every blocked case ends readable (except an
#               insecure page reaching a private address, which no header fixes)
#             - cli, unit tests
#
# verify-full (needs node, npm ci of research/corsguard/oracle (Playwright
# 1.63.0) and its Chromium; ~2 min):
#   oracle    re-run Chromium on the committed corpus; the record must come out
#             byte for byte (the same check as `make oracle-drift.corsguard`)
#   fresh     FRESH new random cases (seed SEED) through Chromium: corsguard
#             must agree on every one
#   fixes     the fixed end states of the corpus (requirements and repaired
#             chains) through Chromium: every one must be readable there too
#
# record (not a gate): regenerate corpus and record after a deliberate change.

SHELL := /bin/bash
.SHELLFLAGS := -o pipefail -c
CARGO ?= cargo
PY ?= python3
NODE ?= node
ROOT := ../..
R := $(ROOT)/research/corsguard/oracle
D := tests/data
LOG := $(ROOT)/target/corsguard-test.log
TMP := $(or $(TMPDIR),/tmp)/corsguard-verify
SEED ?= 2
FRESH ?= 20000

.PHONY: verify verify-full hygiene wasm test setup oracle fresh fixes record

verify: hygiene wasm test
	@echo "corsguard: all quick gates passed"

hygiene:
	@grep -qx '#!\[no_std\]' src/lib.rs || { echo 'corsguard: src/lib.rs is not #![no_std]'; exit 1; }
	@grep -qx '#!\[forbid(unsafe_code)\]' src/lib.rs || { echo 'corsguard: missing #![forbid(unsafe_code)]'; exit 1; }
	@! grep -rnw unsafe src --include=*.rs | grep -v 'forbid(unsafe_code)' || { echo 'corsguard: unsafe in src/'; exit 1; }
	@echo 'corsguard: no_std, forbid(unsafe_code), no unsafe blocks'

wasm:
	$(CARGO) build -q -p corsguard --lib --no-default-features --target wasm32-unknown-unknown
	@echo 'corsguard: wasm32-unknown-unknown no_std build ok'

test:
	@mkdir -p $(ROOT)/target
	$(CARGO) test -q --release -p corsguard -- --nocapture > $(LOG) 2>&1 || { tail -60 $(LOG); exit 1; }
	@grep -oE '(oracle|requirements|repair): [0-9].*' $(LOG)
	@grep -E '^test result' $(LOG) | awk '{p+=$$4; f+=$$6} END {print "corsguard: " p " tests passed, " f " failed"}'

# Playwright from the lockfile; its Chromium is used if present (a sandbox
# with PLAYWRIGHT_BROWSERS_PATH), otherwise installed once.
setup:
	@cd $(R) && { [ -d node_modules/playwright ] || npm ci --ignore-scripts --no-audit --no-fund --loglevel=error; }
	@cd $(R) && $(NODE) -e "const fs=require('fs');const p=require('playwright').chromium.executablePath();process.exit(fs.existsSync(p)?0:1)" \
	  || (cd $(R) && npx playwright install chromium)

verify-full: verify setup oracle fresh fixes

oracle:
	@mkdir -p $(TMP)
	cd $(R) && $(PY) -I gen.py $(TMP)/corpus.jsonl
	@cmp -s $(TMP)/corpus.jsonl $(D)/corpus.jsonl || { echo 'corsguard: gen.py no longer produces tests/data/corpus.jsonl (make record)'; exit 1; }
	cd $(R) && $(NODE) run.mjs $(TMP)/corpus.jsonl $(TMP)/chromium.jsonl
	@cmp -s $(TMP)/chromium.jsonl $(D)/chromium.jsonl || { diff <(tr ',' '\n' < $(D)/chromium.jsonl) <(tr ',' '\n' < $(TMP)/chromium.jsonl) | head -20; echo 'corsguard: Chromium no longer produces the committed record'; exit 1; }
	@echo "corsguard: Chromium re-ran $$(wc -l < $(D)/corpus.jsonl) cases; record identical"

fresh:
	@mkdir -p $(TMP)
	cd $(R) && $(PY) -I gen.py $(TMP)/fresh.jsonl $(SEED) $(FRESH)
	cd $(R) && $(NODE) run.mjs $(TMP)/fresh.jsonl $(TMP)/fresh-rec.jsonl
	CORSGUARD_CORPUS=$(TMP)/fresh.jsonl CORSGUARD_RECORD=$(TMP)/fresh-rec.jsonl \
	  $(CARGO) test -q --release -p corsguard --test oracle -- --nocapture 2>&1 | grep -oE '(oracle: [0-9].*|mismatches.*|test result.*)'

fixes:
	@mkdir -p $(TMP)
	CORSGUARD_REQUIRED_OUT=$(TMP)/required.jsonl CORSGUARD_REPAIRED_OUT=$(TMP)/repaired.jsonl \
	  $(CARGO) test -q --release -p corsguard --test fixes -- --nocapture 2>&1 | grep -oE '(requirements|repair): [0-9].*'
	@for f in required repaired; do \
	  (cd $(R) && $(NODE) run.mjs $(TMP)/$$f.jsonl $(TMP)/$$f-rec.jsonl) || exit 1; \
	  out=$$(CORSGUARD_CORPUS=$(TMP)/$$f.jsonl CORSGUARD_RECORD=$(TMP)/$$f-rec.jsonl \
	    $(CARGO) test -q --release -p corsguard --test oracle -- --nocapture 2>&1) || { echo "$$out" | tail -30; exit 1; }; \
	  n=$$(wc -l < $(TMP)/$$f.jsonl); \
	  echo "$$out" | grep -q "oracle: $$n cases .*: $$n readable," || { echo "$$out" | grep 'oracle:'; echo "corsguard: not every $$f case is readable in Chromium"; exit 1; }; \
	  echo "corsguard: $$f: $$n of $$n readable in Chromium"; \
	done

record:
	cd $(R) && $(PY) -I gen.py $(CURDIR)/$(D)/corpus.jsonl
	cd $(R) && $(NODE) run.mjs $(CURDIR)/$(D)/corpus.jsonl $(CURDIR)/$(D)/chromium.jsonl
