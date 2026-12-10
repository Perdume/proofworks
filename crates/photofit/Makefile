# photofit gate (product bundle: CLI, WebAssembly module, the apps/photofit page).
# Run from the repository root as `make verify.photofit`, or here as `make verify`.
#
# verify (quick, no network; needs python3 and node; about 25 s on 4 vCPU cold):
#   hygiene    deny(unsafe_code) in lib.rs; `unsafe` only in src/wasm.rs (the
#              exported functions); bundle depends on workspace crates only
#              (jpegmeta, zipkit; checked by the root Makefile)
#   test       cargo test: specs.tsv parses and gives the published pixels
#              (413x531, 354x472, 591x827, 600x600), cm -> px rounding against
#              f64 for 700 lengths x 9 DPIs; plan, inspect, clean, finish and zip
#              on the recorded photos in apps/photofit/tests/fixtures (no location
#              left, picture bytes unchanged, orientation kept, DPI in place);
#              5,400 cut and corrupted inputs through every operation; the CLI
#   wasm       crates/photofit builds for wasm32-unknown-unknown
#   dist       apps/photofit/build.py --check: both committed pages are what the
#              app sources build, the engine sources did not change since, the
#              pages fit 1.5 MB, and with the same rustc the embedded engine is
#              byte for byte this checkout's build
#   node       apps/photofit/tests/dist.test.js on the engine embedded in the
#              committed page and on the fresh wasm build: specs, clean, finish,
#              zip, hostile bytes; fit.js crop geometry (20,000 random views), the
#              four quarter-turn transforms, the quality search (highest quality
#              that fits, quality + 1 shown too big, at most 8 encodes) and the
#              "크기 그대로" shrink loop against simulated encoders
#
# verify-full (needs require('playwright') with Chromium, python3 with Pillow and numpy):
#   e2e        apps/photofit/tests/e2e.js opens both pages from disk and feeds five
#              generated originals (12 MP phone JPEG with EXIF orientation 6 and
#              GPS, PNG and WebP with GPS, small and wide JPEGs) through the file
#              picker: 4 specs x 4 limits x 5 photos with the browser's own JPEG
#              encoder (exact pixels, under the limit, highest quality, DPI, no
#              location when read again), right way up, drag and zoom, an
#              impossible limit, downloads and the ZIP byte for byte, "화질 그대로"
#              downloads decoding to the same pixels (Pillow), the viewer's
#              downloads capability, zero network requests, no console errors

SHELL := /bin/bash
CARGO ?= cargo
ROOT := ../..
APP := $(ROOT)/apps/photofit
WASM := $(ROOT)/target/wasm32-unknown-unknown/release/photofit.wasm
LOG := $(ROOT)/target/photofit-test.log

.PHONY: verify verify-full hygiene test wasm dist node e2e

verify: hygiene test wasm dist node

hygiene:
	@grep -qx '#!\[deny(unsafe_code)\]' src/lib.rs || { echo 'photofit: src/lib.rs lacks #![deny(unsafe_code)]'; exit 1; }
	@test "$$(grep -rlw unsafe src --include=*.rs)" = "src/wasm.rs" || { echo 'photofit: unsafe outside src/wasm.rs'; exit 1; }
	@echo 'photofit: deny(unsafe_code), unsafe only in the wasm exports'

test:
	@mkdir -p $(ROOT)/target
	@$(CARGO) test -q -p photofit > $(LOG) 2>&1 || { tail -60 $(LOG); exit 1; }
	@echo "photofit: cargo test ok ($$(grep -c '^test result: ok' $(LOG)) suites: specs, operations on recorded photos, cli, json)"

wasm:
	$(CARGO) build -q --release -p photofit --lib --target wasm32-unknown-unknown
	@echo "photofit: wasm32 build ok ($$(wc -c < $(WASM)) bytes before stripping)"

dist: wasm
	@python3 -I $(APP)/build.py --check

node: wasm
	@node $(APP)/tests/dist.test.js
	@node $(APP)/tests/dist.test.js --wasm $(WASM)

verify-full: verify e2e

e2e:
	@node $(APP)/tests/e2e.js
