# labelprint gate (product bundle: CLI, WebAssembly module, the apps/labelprint page).
# Run from the repository root as `make verify.labelprint`, or here as `make verify`.
#
# verify (quick, no network; needs python3 and node; about 40 s on 4 vCPU warm):
#   hygiene    deny(unsafe_code) in lib.rs; `unsafe` only in src/wasm.rs (the exported
#              functions; the printout's CSP token 'unsafe-inline' is not code); bundle
#              depends on workspace crates only (root Makefile); src/hidden.rs is the file
#              crates/mailmerge has
#   test       cargo test --release:
#              - address lists: .xlsx written by openpyxl, the same saved by LibreOffice
#                as .xls (BIFF8), CP949 CSV, UTF-16 pasted TSV, an HTML table named .xls,
#                Excel 2003 XML; heading words and headings that name something else, title
#                rows, lists without headings, the person's own column choice, pasted cells
#                with line breaks, hidden rows, more rows than are read, spreadsheet row
#                numbers, refusals in words
#              - notes: every two-digit postcode start against the region table, old
#                6-digit codes, codes that lost their leading 0, the 2023 and 2026 area
#                changes, duplicates; a clean list of every region gives no note
#              - layout: the 8 published A4 sheets sit inside the page and every cell
#                lands where the sheet says; random lists on 10 templates keep every
#                line inside its cell (or are reported as overflowing); start cell,
#                copies, postcode order, offsets; all list text escaped in the markup
#              - 1,500 mutated inputs (LABELPRINT_FUZZ) through read, layout and document
#                without a panic; 5,000 addresses laid out under 5 s
#              - the command line: exit codes, --json lines, the printout file
#              - golden.json: the native answers the Node test compares against
#   dist       apps/labelprint/build.py --check: both committed pages are what src/ builds
#              around the committed engine, the engine sources did not change since, the
#              pages fit 1.5 MB, the stand-alone page names no external address
#   node       apps/labelprint/tests/dist.test.js on the engine in the committed page and
#              on a fresh wasm32 build: golden.json matches (metadata, printout length and
#              SHA-256), memory comes back, 5,000 addresses timed
#
# verify-full (needs require('playwright') with Chromium, python3 with pdfplumber; for
# fixtures also openpyxl and LibreOffice):
#   fixtures   research/labelprint/make_fixtures.py writes the six lists again into a
#              scratch folder; the CLI reads them exactly as it reads the committed ones
#   e2e        apps/labelprint/tests/e2e.js opens both pages from disk: an Excel list,
#              the notes, a column changed by hand, a pasted list, templates and options, a
#              list corrected and chosen again; the printout downloaded equals the CLI's
#              byte for byte; Chromium prints the page and the downloaded printouts to PDF
#              and research/labelprint/pdfcheck.py finds every line of every label within
#              1 mm of where the engine put it, inside its cell; zero network requests, no
#              console errors

SHELL := /bin/bash
CARGO ?= cargo
ROOT := ../..
APP := $(ROOT)/apps/labelprint
WASM := $(ROOT)/target/wasm32-unknown-unknown/release/labelprint.wasm
LOG := $(ROOT)/target/labelprint-test.log
CLI := $(ROOT)/target/release/labelprint

.PHONY: verify verify-full hygiene test wasm dist node fixtures e2e

verify: hygiene test wasm dist node

hygiene:
	@grep -qx '#!\[deny(unsafe_code)\]' src/lib.rs || { echo 'labelprint: src/lib.rs lacks #![deny(unsafe_code)]'; exit 1; }
	@test "$$(grep -rlP '\bunsafe\b(?!-)' src --include=*.rs)" = "src/wasm.rs" || { echo 'labelprint: unsafe outside src/wasm.rs'; exit 1; }
	@cmp -s src/hidden.rs ../mailmerge/src/hidden.rs || { echo 'labelprint: src/hidden.rs differs from crates/mailmerge/src/hidden.rs'; exit 1; }
	@echo 'labelprint: deny(unsafe_code), unsafe only in the wasm exports'

test:
	@mkdir -p $(ROOT)/target
	@$(CARGO) test -q --release -p labelprint -- --nocapture > $(LOG) 2>&1 || { tail -60 $(LOG); exit 1; }
	@grep -E '^\.*(golden|random lists|robust):' $(LOG) | sed 's/^\.*/labelprint: /'
	@echo "labelprint: cargo test ok ($$(grep -c '^test result: ok' $(LOG)) suites: read, checks, layout, cli, golden, robust, unit)"

wasm:
	$(CARGO) build -q --release -p labelprint --lib --target wasm32-unknown-unknown
	@echo "labelprint: wasm32 build ok ($$(wc -c < $(WASM)) bytes before stripping)"

dist:
	@python3 $(APP)/build.py --check

node: wasm
	@node $(APP)/tests/dist.test.js
	@node $(APP)/tests/dist.test.js --wasm $(WASM)

verify-full: verify fixtures e2e

fixtures:
	@$(CARGO) build -q --release -p labelprint --bin labelprint
	@set -e; tmp=$(ROOT)/target/labelprint-fixtures; mkdir -p "$$tmp"; \
	python3 $(ROOT)/research/labelprint/make_fixtures.py "$$tmp" > /dev/null; \
	n=0; for f in $(APP)/tests/fixtures/*; do \
	  b=$$(basename "$$f"); \
	  diff <($(CLI) check --json --fail-on never "$$f" | sed 's/^{"input":"[^"]*",//') \
	       <($(CLI) check --json --fail-on never "$$tmp/$$b" | sed 's/^{"input":"[^"]*",//') > /dev/null \
	    || { echo "labelprint: $$b written again reads differently"; exit 1; }; \
	  n=$$((n+1)); \
	done; echo "labelprint: $$n fixtures written again read the same"

e2e:
	@node $(APP)/tests/e2e.js
