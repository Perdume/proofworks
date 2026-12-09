# kmask gate (product bundle: CLI, WebAssembly module, the apps/kmask page).
# Run from the repository root as `make verify.kmask`, or here as `make verify`.
#
# verify (quick, no network; needs python3 and node; about 20 s on 4 vCPU cold):
#   hygiene    deny(unsafe_code) in lib.rs; `unsafe` only in src/wasm.rs (the
#              exported functions); bundle depends on workspace crates only
#              (checked by the root Makefile)
#   test       cargo test: the fixtures in apps/kmask/tests/fixtures (UTF-8,
#              CP949 CSV, UTF-16 TSV) through scan, three mask styles and restore
#              match apps/kmask/tests/golden.json; the CLI (encodings, BOM,
#              table files written, continued, refused)
#   wasm       crates/kmask builds for wasm32-unknown-unknown
#   dist       apps/kmask/build.py --check: both committed pages are what the
#              app sources build, the engine sources did not change since, the
#              pages fit 1.5 MB, and with the same rustc the embedded engine is
#              byte for byte this checkout's build
#   node       apps/kmask/tests/dist.test.js on the engine embedded in the
#              committed page and on the fresh wasm build: golden.json matches,
#              chat-rewritten tokens restore, errors stay metadata, 300 random
#              inputs, throughput floor 20 MB/s for scan and mask
#
# verify-full (needs require('playwright') with Chromium):
#   e2e        apps/kmask/tests/e2e.js opens both pages from disk: paste, review,
#              three styles, category and item toggles, restore, downloads
#              compared byte for byte, a CP949 CSV and a UTF-16 TSV through the
#              file picker, the table saved and loaded in a new tab, the engine
#              in a Web Worker, zero network requests, no console errors

SHELL := /bin/bash
CARGO ?= cargo
ROOT := ../..
APP := $(ROOT)/apps/kmask
WASM := $(ROOT)/target/wasm32-unknown-unknown/release/kmask.wasm
LOG := $(ROOT)/target/kmask-test.log

.PHONY: verify verify-full hygiene test wasm dist node e2e

verify: hygiene test wasm dist node

hygiene:
	@grep -qx '#!\[deny(unsafe_code)\]' src/lib.rs || { echo 'kmask: src/lib.rs lacks #![deny(unsafe_code)]'; exit 1; }
	@test "$$(grep -rlw unsafe src --include=*.rs)" = "src/wasm.rs" || { echo 'kmask: unsafe outside src/wasm.rs'; exit 1; }
	@echo 'kmask: deny(unsafe_code), unsafe only in the wasm exports'

test:
	@mkdir -p $(ROOT)/target
	@$(CARGO) test -q -p kmask > $(LOG) 2>&1 || { tail -60 $(LOG); exit 1; }
	@echo "kmask: cargo test ok ($$(grep -c '^test result: ok' $(LOG)) suites: golden fixtures, cli, json)"

wasm:
	$(CARGO) build -q --release -p kmask --lib --target wasm32-unknown-unknown
	@echo "kmask: wasm32 build ok ($$(wc -c < $(WASM)) bytes before stripping)"

dist: wasm
	@python3 -I $(APP)/build.py --check

node: wasm
	@node $(APP)/tests/dist.test.js
	@node $(APP)/tests/dist.test.js --wasm $(WASM)

verify-full: verify e2e

e2e:
	@node $(APP)/tests/e2e.js
