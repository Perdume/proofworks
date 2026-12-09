# pdfmerge gate (product bundle: zipkit; the pdfpages engine contract is met by
# src/engine.rs until crates/pdfpages merges). Run from the repository root as
# `make verify.pdfmerge`, or here as `make verify`.
#
# verify (quick, no network, no LibreOffice; about 35 s cold on 4 vCPU):
#   hygiene  unsafe code only in src/wasm.rs (the WASM exports), the engine module
#            forbids it; the bundle's zero-external-dependency rule is checked by
#            the root Makefile
#   wasm     the library builds for wasm32-unknown-unknown
#   test     cargo test --release: the 9 fixtures read as pypdf 6.17 and poppler read
#            them (tests/data/expect.tsv) and refused like them; 4 merges and
#            48 split parts reopen with the right pages, turns and boxes; page lists;
#            30,000 mutated fixtures and hand-made traps without a panic
#   readers  every merged and split PDF opened by pypdf (strict) and poppler: turn,
#            boxes, size and pdftotext of each page = its source page; merge-all =
#            pdfunite, single-page splits = pdfseparate
#   app      apps/pdfmerge/dist is fresh (rebuilt from src/ around its WASM) and
#            under 1.5 MB; the WASM and glue inside dist/pdfmerge.html run in Node
#            and give byte-identical PDFs and ZIPs and identical reports to the CLI
#
# verify-full (needs LibreOffice, Playwright + Chromium):
#   fixtures rebuild every fixture (LibreOffice headless, pypdf, the hand-made ones)
#            and check pypdf/poppler still read them as expect.tsv says
#   dist     rebuild the WASM and both pages
#   e2e      both editions in Chromium from file://: drop 3 PDFs, edit the cards
#            (buttons, keyboard, drag, page list, undo), merged download = CLI bytes,
#            split ZIP members = CLI, 0 network requests, 0 console errors

SHELL := /bin/bash
CARGO ?= cargo
PY ?= python3
NODE ?= node
ROOT := ../..
R := $(ROOT)/research/pdfmerge
APP := $(ROOT)/apps/pdfmerge
T := $(ROOT)/target/pdfmerge-gate
BIN := $(ROOT)/target/release/pdfmerge

.PHONY: verify verify-full hygiene wasm test readers app fixtures dist e2e

verify: hygiene wasm test readers app

hygiene:
	@grep -qx '#!\[deny(unsafe_code)\]' src/lib.rs || { echo 'pdfmerge: src/lib.rs lacks #![deny(unsafe_code)]'; exit 1; }
	@grep -qx '#!\[forbid(unsafe_code)\]' src/engine.rs || { echo 'pdfmerge: src/engine.rs lacks #![forbid(unsafe_code)]'; exit 1; }
	@! grep -rln 'allow(unsafe_code)' src --include=*.rs | grep -vx 'src/wasm.rs' || { echo 'pdfmerge: unsafe allowed outside src/wasm.rs'; exit 1; }
	@echo 'pdfmerge: unsafe code only in src/wasm.rs (WASM exports); the engine forbids it'

wasm:
	$(CARGO) build -q --release -p pdfmerge --lib --target wasm32-unknown-unknown
	@echo 'pdfmerge: wasm32-unknown-unknown build ok'

test:
	@rm -rf $(T) && mkdir -p $(T)
	PDFMERGE_DUMP=$(abspath $(T))/out $(CARGO) test -q --release -p pdfmerge -- --nocapture > $(T)/test.log 2>&1 || { tail -60 $(T)/test.log; exit 1; }
	@grep -oE '(fixtures|merges|page lists|pdfmerge robustness): .*' $(T)/test.log

readers:
	@if ! command -v $(PY) >/dev/null || ! command -v pdftotext >/dev/null || ! command -v pdfunite >/dev/null || ! $(PY) -c 'import pypdf' 2>/dev/null; then \
	  echo 'pdfmerge: python3 + pypdf or poppler (pdfinfo, pdftotext, pdfunite, pdfseparate) missing, reader check skipped'; exit 0; fi; \
	$(PY) $(R)/check_readers.py $(T)/out tests/data

app:
	$(CARGO) build -q --release -p pdfmerge
	$(PY) $(APP)/build.py --check
	@if command -v $(NODE) >/dev/null; then $(NODE) $(APP)/tests/node_wasm.mjs $(APP)/dist $(BIN) tests/data; else echo 'pdfmerge: node missing, app engine check skipped'; fi

verify-full: verify fixtures dist e2e

fixtures:
	$(PY) $(R)/make_fixtures.py tests/data --check

dist:
	$(PY) $(APP)/build.py
	@git -C $(ROOT) diff --quiet -- apps/pdfmerge/dist || echo 'pdfmerge: note: rebuilding the WASM here changed dist/ (toolchain difference); the committed dist still passed `app`'

e2e:
	$(NODE) $(APP)/tests/e2e.mjs $(APP)/dist $(BIN) tests/data
