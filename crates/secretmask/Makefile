# secretmask gate (product bundle: CLI, WebAssembly module, the apps/secretmask page).
# Run from the repository root as `make verify.secretmask`, or here as `make verify`.
#
# verify (quick, no network; needs python3 and node; about 20 s on 4 vCPU cold):
#   hygiene    deny(unsafe_code) in lib.rs; `unsafe` only in src/wasm.rs (the
#              exported functions); bundle depends on workspace crates only
#              (checked by the root Makefile)
#   test       cargo test: the secretscan adapter (every look-alike sample
#              found with its kind and verdict, examples Invalid), the
#              fixtures in apps/secretmask/tests/fixtures through scan, three
#              modes and restore against apps/secretmask/tests/golden.json, and
#              the CLI: --check report and exit codes (fails on real-form and
#              unverifiable secrets, passes on examples; --fail-on), --json,
#              the map file (owner-only, continued), restore, --pii, errors
#   wasm       crates/secretmask builds for wasm32-unknown-unknown
#   dist       apps/secretmask/build.py --check: both committed pages are what
#              the app sources build, crates/secretmask did not change since
#              (a change in crates/secretscan or crates/kpii only warns),
#              the pages fit 1.5 MB, and with the same rustc the embedded engine
#              is byte for byte this checkout's build
#   node       apps/secretmask/tests/dist.test.js on the engine embedded in the
#              committed page and on the fresh wasm build: golden.json matches
#              (native == WASM), chat-rewritten tokens restore, the map
#              continues, errors stay metadata, 400 random inputs round-trip,
#              throughput floor 10 MB/s for scan and mask (measured ~20)
#
# verify-full (needs require('playwright') with Chromium):
#   e2e        apps/secretmask/tests/e2e.js opens both pages from disk: paste,
#              review, verdict chips, single items, three modes, restore,
#              downloads compared byte for byte, a file through the picker
#              continuing the map, the map saved and loaded in a new tab,
#              personal data, the sample, the engine in a Web Worker, zero
#              network requests, no console errors

SHELL := /bin/bash
CARGO ?= cargo
ROOT := ../..
APP := $(ROOT)/apps/secretmask
WASM := $(ROOT)/target/wasm32-unknown-unknown/release/secretmask.wasm
LOG := $(ROOT)/target/secretmask-test.log

.PHONY: verify verify-full hygiene test wasm dist node e2e

verify: hygiene test wasm dist node

hygiene:
	@grep -qx '#!\[deny(unsafe_code)\]' src/lib.rs || { echo 'secretmask: src/lib.rs lacks #![deny(unsafe_code)]'; exit 1; }
	@test "$$(grep -rlw unsafe src --include=*.rs)" = "src/wasm.rs" || { echo 'secretmask: unsafe outside src/wasm.rs'; exit 1; }
	@echo 'secretmask: deny(unsafe_code), unsafe only in the wasm exports'

test:
	@mkdir -p $(ROOT)/target
	@$(CARGO) test -q -p secretmask > $(LOG) 2>&1 || { tail -60 $(LOG); exit 1; }
	@echo "secretmask: cargo test ok ($$(grep -c '^test result: ok' $(LOG)) suites: engine, golden fixtures, cli)"

wasm:
	$(CARGO) build -q --release -p secretmask --lib --target wasm32-unknown-unknown
	@echo "secretmask: wasm32 build ok ($$(wc -c < $(WASM)) bytes before stripping)"

dist: wasm
	@python3 -I $(APP)/build.py --check

node: wasm
	@node $(APP)/tests/dist.test.js
	@node $(APP)/tests/dist.test.js --wasm $(WASM)

verify-full: verify e2e

e2e:
	@node $(APP)/tests/e2e.js
