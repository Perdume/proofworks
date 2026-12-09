# sheetform gate (product bundle: zipkit + hanenc + csvguard + ooxml, with stand-ins for
# xlsxread and sheetmap until those merge). Run from the repository root as
# `make verify.sheetform`, or here as `make verify`.
#
# verify (quick, no network, no LibreOffice; about 25 s cold, 6 s warm on 4 vCPU):
#   hygiene  unsafe code only in src/wasm.rs (the WASM exports); the bundle's
#            zero-external-dependency rule is checked by the root Makefile
#   wasm     the library builds for wasm32-unknown-unknown
#   test     cargo test --release: three order-sheet shapes x two target forms give
#            the expected tables and findings (computed from the true orders, not from
#            the files), recipe files round-trip, outputs read back as the table, runs
#            are deterministic; forms and column suggestions; the example recipe;
#            14,000 mutated sources, workbook parts and recipes without a panic;
#            100,000 rows timed
#   readers  every output read by Python csv, and by openpyxl and pandas when installed
#   app      apps/sheetform/dist is fresh (rebuilt from src/ around its WASM) and under
#            1.5 MB; the WASM and glue inside dist/sheetform.html run in Node and give
#            byte-identical files and identical reports to the CLI
#
# verify-full (needs LibreOffice, Playwright + Chromium):
#   readers  as above plus LibreOffice headless (.xlsx exported "as shown")
#   dist     rebuild the WASM and both pages
#   e2e      both editions in Chromium from file://: drop an order sheet and a blank
#            form, finish the matching by hand, download = CLI bytes, save and export
#            the recipe, reload, pick it, drop the next day's file, download = CLI;
#            import a recipe file, CP949 CSV = CLI; 0 network requests, 0 console errors

SHELL := /bin/bash
CARGO ?= cargo
PY ?= python3
NODE ?= node
ROOT := ../..
R := $(ROOT)/research/sheetform
APP := $(ROOT)/apps/sheetform
T := $(ROOT)/target/sheetform-gate
BIN := $(ROOT)/target/release/sheetform

.PHONY: verify verify-full hygiene wasm test readers readers-full app dist e2e

verify: hygiene wasm test readers app

hygiene:
	@grep -qx '#!\[deny(unsafe_code)\]' src/lib.rs || { echo 'sheetform: src/lib.rs lacks #![deny(unsafe_code)]'; exit 1; }
	@! grep -rln 'allow(unsafe_code)' src --include=*.rs | grep -vx 'src/wasm.rs' || { echo 'sheetform: unsafe allowed outside src/wasm.rs'; exit 1; }
	@! grep -rnw unsafe src/standin src/json.rs src/main.rs || { echo 'sheetform: unsafe outside src/wasm.rs'; exit 1; }
	@echo 'sheetform: unsafe code only in src/wasm.rs (WASM exports)'

wasm:
	$(CARGO) build -q -p sheetform --lib --target wasm32-unknown-unknown
	@echo 'sheetform: wasm32-unknown-unknown build ok'

test:
	@rm -rf $(T) && mkdir -p $(T)
	SHEETFORM_DUMP=$(abspath $(T))/out $(CARGO) test -q --release -p sheetform -- --nocapture > $(T)/test.log 2>&1 || { tail -60 $(T)/test.log; exit 1; }
	@grep -oE '(fixtures|forms and suggestions|sheetform robustness|sheetform 100,000 rows): .*' $(T)/test.log

readers:
	@if ! command -v $(PY) >/dev/null; then echo 'sheetform: python3 missing, reader check skipped'; exit 0; fi; \
	SHEETFORM_NO_SOFFICE=1 $(PY) $(R)/check_readers.py $(T)/out tests/data

readers-full:
	$(PY) $(R)/check_readers.py $(T)/out tests/data

app:
	$(CARGO) build -q --release -p sheetform
	$(PY) $(APP)/build.py --check
	@if command -v $(NODE) >/dev/null; then $(NODE) $(APP)/tests/node_wasm.mjs $(APP)/dist $(BIN) tests/data; else echo 'sheetform: node missing, app engine check skipped'; fi

verify-full: verify readers-full dist e2e

dist:
	$(PY) $(APP)/build.py
	@git -C $(ROOT) diff --quiet -- apps/sheetform/dist || echo 'sheetform: note: rebuilding the WASM here changed dist/ (toolchain difference); the committed dist still passed `app`'

e2e:
	$(NODE) $(APP)/tests/e2e.mjs $(APP)/dist $(BIN) tests/data
