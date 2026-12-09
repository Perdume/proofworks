# safecopy gate (product bundle: CLI, WebAssembly module, the apps/safecopy page).
# Run from the repository root as `make verify.safecopy`, or here as `make verify`.
#
# verify (quick, no network; needs python3 and node; about 30 s on 4 vCPU cold):
#   hygiene    deny(unsafe_code) in lib.rs; `unsafe` only in src/wasm.rs (the
#              exported functions); cli_std.rs is scripts/cli_std.rs byte for
#              byte; bundle depends on workspace crates only (root Makefile)
#   test       cargo test: the 14 P33 PDFs (research/safecopy/mk_pdfs.py) give
#              P33's kinds through the paint-log stand-in and maskcheck, the 5
#              correct ones nothing, no report carries the hidden text; P32
#              photo facts (GPS, EXIF thumbnail bytes, bytes after IEND); box
#              verdicts and thumbnail comparison through `run`; the check
#              before download blocks metadata, GPS, thumbnails, trailers and
#              covers that are not opaque; the PDF copy is the card's size, the
#              JPEG byte for byte, no /Info; the AES-256 lock (standin/pdfsec:
#              FIPS 180-4, FIPS 197 and SP 800-38A vectors) opens only with its
#              password; the CLI (check, pdf, exit codes, JSON lines)
#   wasm       crates/safecopy builds for wasm32-unknown-unknown
#   dist       apps/safecopy/build.py --check: both committed pages are what the
#              app sources build, the engine sources did not change since, the
#              pages fit 1.5 MB, and with the same rustc the embedded engine is
#              byte for byte this checkout's build
#   node       apps/safecopy/tests/dist.test.js on the engine embedded in the
#              committed page and on the fresh wasm build: P33 verdicts, native
#              CLI report == WASM report on all 14 PDFs, photo facts, the lock,
#              the check, errors as metadata, box-finder throughput floor
#
# verify-full (needs python3 with Pillow, numpy, pypdf and cryptography,
# reportlab and soffice for the fixtures, and require('playwright') with Chromium):
#   fixtures   research/safecopy/mk_photos.py and mk_pdfs.py rebuild the
#              committed fixtures (photos byte for byte, PDFs by P33's verdicts)
#   e2e        apps/safecopy/tests/e2e.js (LANG=C.UTF-8) opens both pages from
#              disk: the synthetic card photo with EXIF thumbnail and GPS
#              straightened by its four corners, the resident-card template,
#              the watermark, downloads as JPEG, PNG, PDF and password PDF each
#              checked in the page and then by research/safecopy/oracle.py
#              (Pillow, pypdf: no APP1, thumbnail or GPS, covers std <= 1.0, one
#              image and no text, password only); a failed check blocks the
#              save; HEIC advice; EXIF orientation; inspect mode on the P32 trap
#              photos and the 14 P33 PDFs, never "1234567" on screen; the fix
#              button; the artifact page's downloads capability; CSP present
#              and zero network requests; no console errors

SHELL := /bin/bash
CARGO ?= cargo
ROOT := ../..
APP := $(ROOT)/apps/safecopy
WASM := $(ROOT)/target/wasm32-unknown-unknown/release/safecopy.wasm
LOG := $(ROOT)/target/safecopy-test.log

.PHONY: verify verify-full hygiene test wasm dist node fixtures e2e

verify: hygiene test wasm dist node

hygiene:
	@grep -qx '#!\[deny(unsafe_code)\]' src/lib.rs || { echo 'safecopy: src/lib.rs lacks #![deny(unsafe_code)]'; exit 1; }
	@test "$$(grep -rlw unsafe src --include=*.rs)" = "src/wasm.rs" || { echo 'safecopy: unsafe outside src/wasm.rs'; exit 1; }
	@cmp -s src/cli_std.rs $(ROOT)/scripts/cli_std.rs || { echo 'safecopy: src/cli_std.rs differs from scripts/cli_std.rs (run scripts/cli-sync.sh)'; exit 1; }
	@echo 'safecopy: deny(unsafe_code), unsafe only in the wasm exports, cli_std.rs in sync'

test:
	@mkdir -p $(ROOT)/target
	@$(CARGO) test -q -p safecopy > $(LOG) 2>&1 || { tail -60 $(LOG); exit 1; }
	@echo "safecopy: cargo test ok ($$(grep -c '^test result: ok' $(LOG)) suites: P33 PDFs, copies and checks, CLI, stand-ins)"

wasm:
	$(CARGO) build -q --release -p safecopy --lib --target wasm32-unknown-unknown
	@echo "safecopy: wasm32 build ok ($$(wc -c < $(WASM)) bytes before stripping)"

dist: wasm
	@python3 -I $(APP)/build.py --check

node: wasm
	@$(CARGO) build -q -p safecopy --bin safecopy
	@node $(APP)/tests/dist.test.js
	@node $(APP)/tests/dist.test.js --wasm $(WASM)

verify-full: verify fixtures e2e

fixtures:
	@python3 -I $(ROOT)/research/safecopy/mk_photos.py tests/data/photo --check
	@python3 -I $(ROOT)/research/safecopy/mk_pdfs.py tests/data/pdf --check

e2e:
	@LANG=C.UTF-8 node $(APP)/tests/e2e.js
