# stampcut gate (product bundle: CLI, WebAssembly module, the apps/stampcut page).
# Run from the repository root as `make verify.stampcut`, or here as `make verify`.
#
# verify (quick, no network; needs python3 and node; about 12 s on 4 vCPU cold, 6 s warm):
#   hygiene    deny(unsafe_code) in lib.rs; `unsafe` only in src/wasm.rs (the
#              exported functions); bundle depends on workspace crates only
#              (checked by the root Makefile)
#   test       cargo test: the shared cases (apps/stampcut/tests/cases.json)
#              give exactly the committed expected PNGs (long side =
#              round(mm x DPI / 25.4), pHYs = DPI), twice the same bytes; the
#              ink mask's IoU against each fixture's true ink is at least its
#              floor; the CLI writes the same bytes; PNG reader, resampling,
#              rotation, options and errors
#   wasm       crates/stampcut builds for wasm32-unknown-unknown
#   dist       apps/stampcut/build.py --check: both committed pages are what the
#              app sources build, the engine sources did not change since, the
#              pages fit 1.5 MB, and with the same rustc the embedded engine is
#              byte for byte this checkout's build
#   node       apps/stampcut/tests/dist.test.js on the engine embedded in the
#              committed page and on the fresh wasm build: every case byte for
#              byte, inspect / zip / errors as metadata, 300 random pictures,
#              a 12-megapixel export under 20 s (about 0.7 s here)
#
# verify-full (needs require('playwright') with Chromium):
#   e2e        apps/stampcut/tests/e2e.js opens both pages from disk: each case
#              with a `ui` block through the file picker and the controls, the
#              download equal to the expected PNG byte for byte (same alpha mask
#              as the engine, pixel count for the mm and DPI, pHYs); three files
#              into one ZIP, a JPEG, a drag crop, rotation, colour pick, the
#              sample, a HEIC refused in words, the artifact viewer's save; the
#              engine in a Web Worker, zero network requests, no console errors

SHELL := /bin/bash
CARGO ?= cargo
ROOT := ../..
APP := $(ROOT)/apps/stampcut
WASM := $(ROOT)/target/wasm32-unknown-unknown/release/stampcut.wasm
LOG := $(ROOT)/target/stampcut-test.log

.PHONY: verify verify-full hygiene test wasm dist node e2e

verify: hygiene test wasm dist node

hygiene:
	@grep -qx '#!\[deny(unsafe_code)\]' src/lib.rs || { echo 'stampcut: src/lib.rs lacks #![deny(unsafe_code)]'; exit 1; }
	@test "$$(grep -rlw unsafe src --include=*.rs)" = "src/wasm.rs" || { echo 'stampcut: unsafe outside src/wasm.rs'; exit 1; }
	@echo 'stampcut: deny(unsafe_code), unsafe only in the wasm exports'

test:
	@mkdir -p $(ROOT)/target
	@$(CARGO) test -q -p stampcut > $(LOG) 2>&1 || { tail -60 $(LOG); exit 1; }
	@echo "stampcut: cargo test ok ($$(grep -c '^test result: ok' $(LOG)) suites: cases byte for byte, IoU floors, cli, units)"

wasm:
	$(CARGO) build -q --release -p stampcut --lib --target wasm32-unknown-unknown
	@echo "stampcut: wasm32 build ok ($$(wc -c < $(WASM)) bytes before stripping)"

dist: wasm
	@python3 -I $(APP)/build.py --check

node: wasm
	@node $(APP)/tests/dist.test.js
	@node $(APP)/tests/dist.test.js --wasm $(WASM)

verify-full: verify e2e

e2e:
	@node $(APP)/tests/e2e.js
