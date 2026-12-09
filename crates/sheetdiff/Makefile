# sheetdiff gate (product bundle: CLI, WebAssembly module, the apps/sheetdiff page).
# Run from the repository root as `make verify.sheetdiff`, or here as `make verify`.
#
# verify (quick, no network; needs python3 and node; about 30 s on 4 vCPU cold):
#   hygiene    deny(unsafe_code) in lib.rs; `unsafe` only in src/wasm.rs (the
#              exported functions); bundle depends on workspace crates only
#              (checked by the root Makefile)
#   test       cargo test: the fixture pairs in apps/sheetdiff/tests/fixtures
#              (key, no key, duplicate key, header order, CP949 CSV, CSV
#              against xlsx; 11 cases) match apps/sheetdiff/tests/golden.json;
#              each report read back shows the same rows and marks exactly the
#              added rows and changed cells; damaged files never panic; the
#              stand-in engines' own tests (rebuild b from a and the diff on
#              random tables, 50,000 rows); the CLI
#   wasm       crates/sheetdiff builds for wasm32-unknown-unknown
#   dist       apps/sheetdiff/build.py --check: both committed pages are what
#              the app sources build, the engine sources did not change since,
#              the pages fit 1.5 MB, and with the same rustc the embedded
#              engine is byte for byte this checkout's build
#   node       apps/sheetdiff/tests/dist.test.js on the engine embedded in the
#              committed page and on the fresh wasm build: golden.json matches
#              (comparison JSON, report and CSV bytes), errors stay metadata,
#              damaged inputs, time ceiling for 50,000 x 8 rows
#
# verify-full (needs openpyxl, LibreOffice and require('playwright') with Chromium):
#   oracle     research/sheetdiff/open_reports.py: every report opens in
#              openpyxl with the right fills and row counts, and LibreOffice
#              converts the marked sheet to the same cells
#   e2e        apps/sheetdiff/tests/e2e.js opens both pages from disk: files
#              through the pickers, key and option changes, downloads compared
#              byte for byte, two files dropped at once, swap, a broken file,
#              the sample, the engine in a Web Worker, zero network requests,
#              no console errors

SHELL := /bin/bash
CARGO ?= cargo
ROOT := ../..
APP := $(ROOT)/apps/sheetdiff
WASM := $(ROOT)/target/wasm32-unknown-unknown/release/sheetdiff.wasm
LOG := $(ROOT)/target/sheetdiff-test.log

.PHONY: verify verify-full hygiene test wasm dist node oracle e2e

verify: hygiene test wasm dist node

hygiene:
	@grep -qx '#!\[deny(unsafe_code)\]' src/lib.rs || { echo 'sheetdiff: src/lib.rs lacks #![deny(unsafe_code)]'; exit 1; }
	@test "$$(grep -rlw unsafe src --include=*.rs)" = "src/wasm.rs" || { echo 'sheetdiff: unsafe outside src/wasm.rs'; exit 1; }
	@echo 'sheetdiff: deny(unsafe_code), unsafe only in the wasm exports'

test:
	@mkdir -p $(ROOT)/target
	@$(CARGO) test -q -p sheetdiff > $(LOG) 2>&1 || { tail -60 $(LOG); exit 1; }
	@echo "sheetdiff: cargo test ok ($$(grep -c '^test result: ok' $(LOG)) suites: golden fixtures, report read back, stand-in engines, cli)"

wasm:
	$(CARGO) build -q --release -p sheetdiff --lib --target wasm32-unknown-unknown
	@echo "sheetdiff: wasm32 build ok ($$(wc -c < $(WASM)) bytes before stripping)"

dist: wasm
	@python3 -I $(APP)/build.py --check

node: wasm
	@node $(APP)/tests/dist.test.js
	@node $(APP)/tests/dist.test.js --wasm $(WASM)

verify-full: verify oracle e2e

oracle:
	$(CARGO) build -q --release -p sheetdiff --bin sheetdiff
	@python3 -I $(ROOT)/research/sheetdiff/open_reports.py $(ROOT)/target/release/sheetdiff

e2e:
	@node $(APP)/tests/e2e.js
