# copycheck gate (product bundle: simdoc + doctext + hwp5read + pdftext + pdfpages + zipkit +
# hanenc + ooxml). Run from the repository root as `make verify.copycheck`, or here as
# `make verify`.
#
# verify (quick, no network; 75 s cold with 2 build jobs on a busy 4 vCPU machine, the tests
# themselves about 2 s):
#   hygiene  unsafe code only in src/wasm.rs (the WASM exports); src/page.rs is the file in
#            doccompare; the bundle's zero-external-dependency rule is checked by the root
#            Makefile
#   test     cargo test --release:
#            - fixtures: a class of 8 essays with 6 planted copies and its assignment sheet as
#              .txt (UTF-8, CP949, UTF-16), .docx (LibreOffice, docxwrite), .odt, PDF
#              (LibreOffice), .html (LibreOffice), .hwpx (python-hwpx, hwpxwrite) and .hwp
#              (hwp5read's writer): the same 6 pairs every time (tests/data/class/expected.tsv), 15 without the
#              sheet; the class as one archive with a folder per student (UTF-8 and CP949
#              names, macOS and Windows leftovers); 24 files refused with their reason while the
#              rest is compared; an essay that starts with "BMI" or speaks of %PDF- is a text;
#              the JSON line and the workbook agree
#            - scans and pictures: pages that are pictures with a scanner's mark, a fax header
#              or a name line on them are never compared as text; a name line and a photo is
#              read in part, in every format
#            - unread: a PDF page that does not decode, letters without Unicode, a damaged .hwp,
#              a locked package, an empty archive and files the page could not open are said, and
#              the result is not ok
#            - columns: essays and an assignment sheet in PDFs of 2 and 3 columns are the same
#              essays in .docx and the same sheet; LibreOffice's page letter for letter
#            - markup: essays in Moodle's and Word's web pages, .hml and .ipynb share only what
#              was copied, never a tag; links and .mht files are refused
#            - same files: one file from two students (two archives, two folders, two scans) is
#              kept, named apart and said
#            - handout: a form's page header and footer (docx, hwpx, odt, hwp, PDF) are left out
#              of one-page PDFs of it
#            - common: a form 30 essays share and nobody gave is said once, not as 435 pairs; so
#              is a paragraph in 10 of them, with its files
#            - properties: simdoc's P25 corpus in random formats and archives = simdoc on the
#              raw texts, passage for passage; 60 random classes give exactly their planted
#              copies (as written, spaces removed, other punctuation), whatever the order
#            - damage (4,200 mutated files, no panic), an archive entry that claims 4 GB,
#              speed (P25, 120 essays, two theses of 400,000 characters, PDFs whose pages share
#              one resource dictionary, a web page whose tags never end, 7,000 passages in ten long
#              files, 2,000 pairs with one)
#            - the command line: help, exit codes, folders, standard input, --json, --xlsx,
#              --text, options
#   app      apps/copycheck/dist is fresh (rebuilt from src/ around its compressed WASM) and
#            under 1.5 MB; the WASM and glue inside dist/copycheck.html run in Node and give
#            the CLI's JSON line and workbook bytes for the class in every format, mixed, in
#            an archive and with options; the page's inflater = zlib
#
# verify-full (needs LibreOffice, python-hwpx, Playwright + Chromium):
#   oracle   the text copycheck reads from every class fixture against LibreOffice's text
#            export (.docx, .odt), python-hwpx's TextExtractor (.hwpx) and the source texts
#            (.hwp, CP949, .html, PDF); 24 random essays made by LibreOffice and python-hwpx give the
#            same pairs in every format and mixed
#   dist     rebuild the WASM and both pages
#   e2e      both editions in Chromium from file://: the class and the sheet, pairs, passages
#            marked on both sides, sheet out and back, a scanned PDF, a folder, the Excel file =
#            CLI bytes, the example (also without DecompressionStream and Worker), 0 network
#            requests, 0 console errors

SHELL := /bin/bash
CARGO ?= cargo
PY ?= python3
NODE ?= node
ROOT := ../..
R := $(ROOT)/research/copycheck
APP := $(ROOT)/apps/copycheck
T := $(ROOT)/target/copycheck-gate
BIN := $(ROOT)/target/release/copycheck
VENV := $(ROOT)/target/copycheck-venv

.PHONY: verify verify-full hygiene test app oracle dist e2e venv

verify: hygiene test app

hygiene:
	@grep -qx '#!\[deny(unsafe_code)\]' src/lib.rs || { echo 'copycheck: src/lib.rs lacks #![deny(unsafe_code)]'; exit 1; }
	@! grep -rnE '(^|[^_a-z])unsafe([^-_a-z]|$$)' src --include=*.rs | grep -v '^src/wasm.rs:' | grep -vE '^src/lib.rs:[0-9]+:#!\[deny\(unsafe_code\)\]$$' || { echo 'copycheck: unsafe outside src/wasm.rs'; exit 1; }
	@cmp -s src/page.rs ../doccompare/src/page.rs || { echo 'copycheck: src/page.rs differs from crates/doccompare/src/page.rs'; exit 1; }
	@echo 'copycheck: unsafe code only in src/wasm.rs (WASM exports)'

test:
	@rm -rf $(T) && mkdir -p $(T)
	$(CARGO) test -q --release -p copycheck -- --nocapture --test-threads 4 > $(T)/test.log 2>&1 || { tail -60 $(T)/test.log; exit 1; }
	@grep -oE '\b(fixtures|handout|archive|refusals|outputs|scans|pictures|unread|columns|markup|same files|common|properties|damage|forged|speed|cli): .*' $(T)/test.log
	@grep -E '^test result' $(T)/test.log | awk '{p+=$$4; f+=$$6} END {print "copycheck: " p " tests passed, " f " failed"}'

app:
	$(CARGO) build -q --release -p copycheck
	$(PY) $(APP)/build.py --check
	@if command -v $(NODE) >/dev/null; then $(NODE) $(APP)/tests/node_wasm.mjs $(APP)/dist $(BIN) tests/data/class; else echo 'copycheck: node missing, app engine check skipped'; fi

verify-full: verify oracle dist e2e

# python-hwpx in a venv under target/ (research/copycheck/requirements.txt)
venv:
	@test -x $(VENV)/bin/python || $(PY) -m venv $(VENV)
	@$(VENV)/bin/python -c 'import hwpx' 2>/dev/null || $(VENV)/bin/pip install -q -r $(R)/requirements.txt

oracle: venv
	$(CARGO) build -q --release -p copycheck
	$(VENV)/bin/python $(R)/oracle.py $(BIN) tests/data/class 24

dist:
	$(PY) $(APP)/build.py
	@git -C $(ROOT) diff --quiet -- apps/copycheck/dist || echo 'copycheck: note: rebuilding the WASM here changed dist/ (toolchain difference); the committed dist still passed `app`'

e2e:
	$(NODE) $(APP)/tests/e2e.mjs $(APP)/dist $(BIN) tests/data/class
