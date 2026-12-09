# saenggibu gate (product bundle: CLI, WebAssembly module, the apps/saenggibu page).
# Run from the repository root as `make verify.saenggibu`, or here as `make verify`.
#
# verify (quick, no network; needs python3 and node; about 30 s on 4 vCPU cold):
#   hygiene    deny(unsafe_code) in lib.rs; `unsafe` only in src/wasm.rs (the
#              exported functions); bundle depends on workspace crates only
#              (checked by the root Makefile)
#   test       cargo test: check (bytes, limits, findings with UTF-16 offsets,
#              the area's allowances, the school's own names, the cut), info,
#              the fixtures in apps/saenggibu/tests/fixtures through check and
#              batch against apps/saenggibu/tests/golden.json, the report read
#              back (added columns, fills, notes), bad files, and the CLI
#   wasm       crates/saenggibu builds for wasm32-unknown-unknown
#   dist       apps/saenggibu/build.py --check: both committed pages are what
#              the app sources build, the engine sources did not change since,
#              the pages fit 1.5 MB, and with the same rustc the embedded engine
#              is byte for byte this checkout's build
#   node       apps/saenggibu/tests/dist.test.js on the engine embedded in the
#              committed page and on the fresh wasm build: golden.json matches
#              (native == WASM, report bytes too), 400 random texts against an
#              independent byte count, errors stay metadata, speed floors
#
# verify-full (needs require('playwright') with Chromium; python3 with openpyxl
# and LibreOffice for the report check):
#   e2e        apps/saenggibu/tests/e2e.js opens both pages from disk: paste,
#              bytes, underlines, the cut and copy, line break 2 bytes, levels
#              and years, the school's own names, kept text only when asked, a
#              class file through the picker, the table and a cell's detail, a
#              column switched off, the report downloaded and compared byte for
#              byte, a CP949 CSV by drag and drop, the sample, the engine in a
#              Web Worker, zero network requests, no console errors
#   oracle     research/saenggibu/check_report.py: the report opened by openpyxl
#              (fills, notes) and converted by LibreOffice (cell texts)

SHELL := /bin/bash
CARGO ?= cargo
ROOT := ../..
APP := $(ROOT)/apps/saenggibu
WASM := $(ROOT)/target/wasm32-unknown-unknown/release/saenggibu.wasm
LOG := $(ROOT)/target/saenggibu-test.log

.PHONY: verify verify-full hygiene test wasm dist node e2e oracle

verify: hygiene test wasm dist node

hygiene:
	@grep -qx '#!\[deny(unsafe_code)\]' src/lib.rs || { echo 'saenggibu: src/lib.rs lacks #![deny(unsafe_code)]'; exit 1; }
	@test "$$(grep -rlw unsafe src --include=*.rs)" = "src/wasm.rs" || { echo 'saenggibu: unsafe outside src/wasm.rs'; exit 1; }
	@echo 'saenggibu: deny(unsafe_code), unsafe only in the wasm exports'

test:
	@mkdir -p $(ROOT)/target
	@$(CARGO) test -q -p saenggibu > $(LOG) 2>&1 || { tail -60 $(LOG); exit 1; }
	@echo "saenggibu: cargo test ok ($$(grep -c '^test result: ok' $(LOG)) suites: unit, golden fixtures and report, cli)"

wasm:
	$(CARGO) build -q --release -p saenggibu --lib --target wasm32-unknown-unknown
	@echo "saenggibu: wasm32 build ok ($$(wc -c < $(WASM)) bytes before stripping)"

dist: wasm
	@python3 -I $(APP)/build.py --check

node: wasm
	@node $(APP)/tests/dist.test.js
	@node $(APP)/tests/dist.test.js --wasm $(WASM)

verify-full: verify e2e oracle

e2e:
	@node $(APP)/tests/e2e.js

oracle:
	@$(CARGO) build -q -p saenggibu
	@python3 -I $(ROOT)/research/saenggibu/check_report.py $(ROOT)/target/debug/saenggibu
