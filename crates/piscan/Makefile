# piscan gate. Run from the repository root as `make verify.piscan`, or here
# as `make verify`.
#
# verify (no network, no LibreOffice; needs Node for the page engine):
#   hygiene   deny(unsafe_code) in the library, `unsafe` only in src/wasm.rs (the
#             WebAssembly exports); src/page.rs is the file in doccompare; the root
#             gate checks the bundle depends on workspace crates only
#   test      cargo test --release:
#             - cases: 29 files written by openpyxl, reportlab, pypdf, Info-ZIP and
#               LibreOffice (research/piscan/gen_cases.py: rosters with and without
#               hyphens, numbers stored as numbers, a hidden sheet, CP949 and UTF-16
#               text, Word with a table and a tracked deletion, HWPX with its preview,
#               PDF text, an empty-password PDF, a locked PDF and ZIP, a scan, a damaged
#               workbook, old .doc/.xls/HWP 3, ODT, PowerPoint, 7z, decoy order
#               numbers): every planted value counted at its tier, every unread file
#               with its reason, 0 false alarms in the files without any
#             - passwords open locked PDF/ZIP/Office files only with the right one;
#               Hangul 5.0 files built here; the locked copy reopens with its password
#               only; the result workbook holds no value piscan can find; 1,664 cut or
#               bit-flipped files without a panic; the command line = the library
#             - built here, found or listed as not read: numbers stored as floats, with
#               every dash and space, split over cells, under titles above the header
#               row; memos, text boxes, form fields, files inside documents; pages of
#               pictures or of letters without a character; formats without a reader,
#               locks that no password opens here; links and files already there; time
#               linear in the size of a file
#   page      build the page from src with a freshly compiled engine, and require
#             its engine to give the command line's report for every case, the same
#             result workbook bytes and the same locked copy bytes for one seed (Node)
#   dist      the committed apps/piscan/dist pages were built from the current src,
#             and their engine also matches the command line
#
# verify-full (needs python3 with research/piscan/requirements.txt, Info-ZIP zip,
# LibreOffice headless, Playwright):
#   cases     regenerate the cases into a scratch directory and match them again
#   bulk      probe P28 again with the real engine: 600 files (xlsx, docx, hwpx,
#             CP949 csv, txt, pdf), every planted value found, 0 sure false alarms
#   e2e       the committed pages in Chromium from file://: pick the cases folder,
#             counts = command line, result workbook byte-identical before and after
#             a password, the locked copy opens with its password only, the example,
#             0 network requests, 0 console errors

SHELL := /bin/bash
CARGO ?= cargo
PY ?= python3
NODE ?= node
ROOT := ../..
APP := $(ROOT)/apps/piscan
CASES := $(ROOT)/research/piscan/cases
GEN := $(ROOT)/research/piscan/gen_cases.py
BIN := $(ROOT)/target/release/piscan
GATE := /tmp/piscan-gate
LOG := $(ROOT)/target/piscan-test.log
SUMMARY := (cases:|passwords:|office:|hwp:|lock:|workbook:|damaged:|cli:)

.PHONY: verify verify-full hygiene test page dist cases bulk e2e

verify: hygiene test page dist

hygiene:
	@grep -qx '#!\[deny(unsafe_code)\]' src/lib.rs || { echo 'piscan: src/lib.rs lacks #![deny(unsafe_code)]'; exit 1; }
	@! grep -rnw unsafe src --include=*.rs | grep -v '^src/wasm.rs:' || { echo 'piscan: unsafe outside src/wasm.rs'; exit 1; }
	@cmp -s src/page.rs ../doccompare/src/page.rs || { echo 'piscan: src/page.rs differs from crates/doccompare/src/page.rs'; exit 1; }
	@echo 'piscan: deny(unsafe_code), unsafe only in the WebAssembly exports'

test:
	@mkdir -p $(ROOT)/target
	$(CARGO) test -q --release -p piscan -- --nocapture --test-threads 4 > $(LOG) 2>&1 || { tail -60 $(LOG); exit 1; }
	@grep -oE '^\.*$(SUMMARY).*' $(LOG) | sed 's/^\.*//'

page:
	@mkdir -p $(GATE)
	$(CARGO) build -q --release -p piscan
	$(PY) $(APP)/build.py --out $(GATE)/page
	$(NODE) $(APP)/test/parity.mjs $(GATE)/page/piscan.html $(BIN) $(CASES)

dist:
	@mkdir -p $(GATE)
	$(PY) $(APP)/build.py --check
	$(NODE) $(APP)/test/parity.mjs $(APP)/dist/piscan.html $(BIN) $(CASES) > $(GATE)/dist.log 2>&1 || { cat $(GATE)/dist.log; echo 'piscan: the committed page is stale, run apps/piscan/build.py'; exit 1; }
	@sed 's/^/dist /' $(GATE)/dist.log

verify-full: verify cases bulk e2e

cases:
	@mkdir -p $(GATE)
	$(PY) $(GEN) cases --out $(GATE)/cases
	PISCAN_CASES=$(GATE)/cases $(CARGO) test -q --release -p piscan --test cases -- --nocapture > $(GATE)/cases.log 2>&1 || { tail -40 $(GATE)/cases.log; exit 1; }
	@grep -oE '^\.*(cases:|passwords:).*' $(GATE)/cases.log | sed 's/^\.*/fresh /'
	@cmp -s $(GATE)/cases/manifest.tsv $(CASES)/manifest.tsv && echo 'fresh cases: manifest unchanged' || { echo 'piscan: regenerated manifest differs'; diff $(GATE)/cases/manifest.tsv $(CASES)/manifest.tsv; exit 1; }

bulk:
	@mkdir -p $(GATE)
	$(CARGO) build -q --release -p piscan
	$(PY) $(GEN) bulk --out $(GATE)/bulk
	$(PY) $(GEN) check-bulk --bin $(BIN) --dir $(GATE)/bulk

e2e:
	$(CARGO) build -q --release -p piscan
	LANG=C.UTF-8 LC_ALL=C.UTF-8 $(NODE) $(APP)/test/e2e.mjs $(APP)/dist $(BIN) $(CASES)
