# sendcheck gate. Run from the repository root as `make verify.sendcheck`, or here
# as `make verify`.
#
# verify (no network, no LibreOffice; needs Node for the page engine):
#   hygiene   deny(unsafe_code) in the library, `unsafe` only in src/wasm.rs (the
#             WebAssembly exports); the root gate checks the bundle depends on
#             workspace crates only
#   test      cargo test --release:
#             - cases: 13 workbooks shaped like the ones that leak (research/sendcheck/
#               gen_cases.py: a hidden sheet of 409 students, a very hidden contact
#               sheet, hidden columns of applicants, ;;; and white text, comments and
#               document authors, filtered rows, a pivot cache whose source sheet is
#               gone, a hidden sheet that formulas read, decoy numbers, LibreOffice
#               round trips): every planted value counted in exactly its place
#             - copies: the recommended copy of every case and every ooxmlscan
#               fixture (73 files) has no personal data left in hidden places, nothing
#               left that was asked for, a sound package, the same visible text, and
#               the same bytes when made twice
#             - zip path = unpacked path for the 60 fixtures; refusals (empty, not a
#               zip, .xls, encrypted, Word, duplicate names, compression bomb ratio and
#               size caps); options; 1,500 damaged files without a panic
#   page      build the page from src with a freshly compiled engine, and require
#             its engine to give the command line's check report, copy report and
#             copy bytes for all 73 files (Node)
#   dist      the committed apps/sendcheck/dist pages were built from the current
#             src, and their engine also matches the command line on all 73 files
#
# verify-full (needs python3 + openpyxl 3.1, LibreOffice headless, Playwright):
#   cases     regenerate the cases into a scratch directory and count them again
#   oracle    open every recommended copy with openpyxl (same visible cells,
#             formulas and values) and LibreOffice (same visible values as its own
#             re-save of the original)
#   e2e       the committed pages in Chromium from file://: drop three workbooks,
#             report = command line, downloaded copy byte-identical, the example and
#             a refusal shown, 0 network requests, 0 console errors

SHELL := /bin/bash
CARGO ?= cargo
PY ?= python3
NODE ?= node
ROOT := ../..
APP := $(ROOT)/apps/sendcheck
CASES := $(ROOT)/research/sendcheck/cases
FIXTURES := $(ROOT)/research/ooxmlscan/fixtures
BIN := $(ROOT)/target/release/sendcheck
GATE := /tmp/sendcheck-gate
LOG := $(ROOT)/target/sendcheck-test.log
SUMMARY := (cases:|copies:|zip path:|rewrite:|refusals:|damaged:)

.PHONY: verify verify-full hygiene test page dist cases oracle e2e

verify: hygiene test page dist

hygiene:
	@grep -qx '#!\[deny(unsafe_code)\]' src/lib.rs || { echo 'sendcheck: src/lib.rs lacks #![deny(unsafe_code)]'; exit 1; }
	@! grep -rnw unsafe src --include=*.rs | grep -v '^src/wasm.rs:' || { echo 'sendcheck: unsafe outside src/wasm.rs'; exit 1; }
	@echo 'sendcheck: deny(unsafe_code), unsafe only in the WebAssembly exports'

test:
	@mkdir -p $(ROOT)/target
	$(CARGO) test -q --release -p sendcheck -- --nocapture --test-threads 4 > $(LOG) 2>&1 || { tail -60 $(LOG); exit 1; }
	@grep -oE '^\.*$(SUMMARY).*' $(LOG) | sed 's/^\.*//'

page:
	@mkdir -p $(GATE)
	$(CARGO) build -q --release -p sendcheck
	$(PY) $(APP)/build.py --out $(GATE)/page
	$(NODE) $(APP)/test/parity.mjs $(GATE)/page/sendcheck.html $(BIN) $(CASES) $(FIXTURES)

dist:
	@mkdir -p $(GATE)
	$(PY) $(APP)/build.py --check
	$(NODE) $(APP)/test/parity.mjs $(APP)/dist/sendcheck.html $(BIN) $(CASES) $(FIXTURES) > $(GATE)/dist.log 2>&1 || { cat $(GATE)/dist.log; echo 'sendcheck: the committed page is stale, run apps/sendcheck/build.py'; exit 1; }
	@sed 's/^/dist /' $(GATE)/dist.log

verify-full: verify cases oracle e2e

cases:
	@mkdir -p $(GATE)
	$(PY) $(ROOT)/research/sendcheck/gen_cases.py --out $(GATE)/cases
	SENDCHECK_CASES=$(GATE)/cases $(CARGO) test -q --release -p sendcheck --test cases -- --nocapture > $(GATE)/cases.log 2>&1 || { tail -40 $(GATE)/cases.log; exit 1; }
	@grep -oE '^\.*(cases:|copies:).*' $(GATE)/cases.log | sed 's/^\.*/fresh /'
	@cmp -s $(GATE)/cases/manifest.tsv $(CASES)/manifest.tsv && echo 'fresh cases: manifest unchanged' || { echo 'sendcheck: regenerated manifest differs'; diff $(GATE)/cases/manifest.tsv $(CASES)/manifest.tsv; exit 1; }

oracle:
	$(CARGO) build -q --release -p sendcheck
	$(PY) -W ignore $(ROOT)/research/sendcheck/oracle_copies.py --bin $(BIN)

e2e:
	$(CARGO) build -q --release -p sendcheck
	$(NODE) $(APP)/test/e2e.mjs $(APP)/dist $(BIN) $(CASES)
