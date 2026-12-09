# img2pdf gate (product bundle: CLI, WebAssembly module, the apps/img2pdf page).
# Run from the repository root as `make verify.img2pdf`, or here as `make verify`.
#
# verify (quick, no network; needs python3 and node; about 25 s on 4 vCPU cold):
#   hygiene    deny(unsafe_code) in lib.rs; `unsafe` only in src/wasm.rs (the
#              exported functions); bundle depends on workspace crates only
#              (checked by the root Makefile)
#   test       cargo test: the pdfpages stand-in (JPEG SOFn and Adobe APP14,
#              PNG IHDR / PLTE / tRNS, the eight orientation matrices, layout,
#              numbers); the six cases in apps/img2pdf/tests/golden.json equal
#              apps/img2pdf/tests/expected/*.pdf byte for byte; every JPEG
#              fixture's stream is the jpegmeta-stripped file with the same
#              picture segments and no EXIF, XMP, GPS, comment or trailer; PNG
#              metadata never reaches the PDF; refused files say why; the PNG
#              writer (alpha on white, grey detection, filters, zlib) decodes
#              back exactly; 3,000+ cut and mutated files without a panic; CLI
#   wasm       crates/img2pdf builds for wasm32-unknown-unknown
#   dist       apps/img2pdf/build.py --check: both committed pages are what the
#              app sources build, the engine sources did not change since, the
#              pages fit 1.5 MB, and with the same rustc the embedded engine is
#              byte for byte this checkout's build
#   node       apps/img2pdf/tests/dist.test.js on the engine embedded in the
#              committed page and on the fresh wasm build: the golden PDFs byte
#              for byte (native == WASM), location removed, refusals, the PNG
#              writer, errors as metadata, throughput floor 60 MB/s
#
# verify-full (needs python3 with Pillow and pypdf, poppler-utils, and
# require('playwright') with Chromium):
#   oracle     research/img2pdf/oracle.py on the golden PDFs: pypdf (strict)
#              and pdfinfo / pdfimages / pdftotext open them; MediaBox is the
#              paper asked for; JPEG streams carry the source's picture
#              segments byte for byte and decode to its exact pixels, and
#              `pdfimages -all` extracts the same bytes; PNG pages decode to
#              the source's pixels; no metadata anywhere; pdftoppm renders
#              every page upright (each wrong orientation at least 3x further)
#   e2e        apps/img2pdf/tests/e2e.js opens both pages from disk: files
#              through the picker, HEIC advice, turns, reordering by buttons
#              and by dragging, the download equal to the engine's build of
#              the original files and passing the oracle, WebP and transparent
#              PNG converted, crop, four-corner straightening, black and white,
#              three large photos under a 1 MB limit, the sample, the viewer's
#              downloads capability, zero network requests, no console errors

SHELL := /bin/bash
CARGO ?= cargo
ROOT := ../..
APP := $(ROOT)/apps/img2pdf
WASM := $(ROOT)/target/wasm32-unknown-unknown/release/img2pdf.wasm
LOG := $(ROOT)/target/img2pdf-test.log

.PHONY: verify verify-full hygiene test wasm dist node oracle e2e

verify: hygiene test wasm dist node

hygiene:
	@grep -qx '#!\[deny(unsafe_code)\]' src/lib.rs || { echo 'img2pdf: src/lib.rs lacks #![deny(unsafe_code)]'; exit 1; }
	@test "$$(grep -rlw unsafe src --include=*.rs)" = "src/wasm.rs" || { echo 'img2pdf: unsafe outside src/wasm.rs'; exit 1; }
	@echo 'img2pdf: deny(unsafe_code), unsafe only in the wasm exports'

test:
	@mkdir -p $(ROOT)/target
	@$(CARGO) test -q -p img2pdf > $(LOG) 2>&1 || { tail -60 $(LOG); exit 1; }
	@echo "img2pdf: cargo test ok ($$(grep -c '^test result: ok' $(LOG)) suites: stand-in, golden PDFs, operations and CLI)"

wasm:
	$(CARGO) build -q --release -p img2pdf --lib --target wasm32-unknown-unknown
	@echo "img2pdf: wasm32 build ok ($$(wc -c < $(WASM)) bytes before stripping)"

dist: wasm
	@python3 -I $(APP)/build.py --check

node: wasm
	@node $(APP)/tests/dist.test.js
	@node $(APP)/tests/dist.test.js --wasm $(WASM)

verify-full: verify oracle e2e

oracle:
	@python3 -I $(ROOT)/research/img2pdf/oracle.py

e2e:
	@node $(APP)/tests/e2e.js
