# photosort gate (product bundle: CLI, WebAssembly module, the apps/photosort page).
# Run from the repository root as `make verify.photosort`, or here as `make verify`.
#
# verify (quick, no network; needs python3 and node; about 30 s on 4 vCPU cold):
#   hygiene    deny(unsafe_code) in lib.rs; `unsafe` only in src/wasm.rs (the
#              exported functions); bundle depends on workspace crates only
#              (checked by the root Makefile)
#   test       cargo test: capture times (EXIF through jpegmeta, XMP, QuickTime
#              creationdate, ©day, mvhd, the file-name patterns, modified
#              time), the range reader (an iPhone MOV with moov after mdat in
#              three rounds, every cut of every box without a panic), dHash
#              (turns, sure-bit masks, `within` == `distance <= t` on 4,000
#              random pairs and every threshold), plan rules (same-second
#              suffixes, stems kept together, identical and similar sets, the
#              list), the ZIP writer read back by zipkit (ZIP64 too), the
#              operations, and the fixture album against
#              apps/photosort/tests/golden.json: every time and its source,
#              every name under three option cases, the sets with their margins
#              (copies within 4 bits, other photos 15 or more, threshold 7),
#              the same plan for any order of files, and the default ZIP
#   wasm       crates/photosort builds for wasm32-unknown-unknown
#   dist       apps/photosort/build.py --check: both committed pages are what the
#              app sources build, the engine sources did not change since, the
#              pages fit 1.5 MB, and with the same rustc the embedded engine is
#              byte for byte this checkout's build
#   node       apps/photosort/tests/dist.test.js on the engine embedded in the
#              committed page and on the fresh wasm build: the page's own file
#              reader (whole and by ranges) on every fixture, plans, the
#              default ZIP byte for byte the native one, keep / leave out,
#              errors as metadata, floors: hashing 60 MB/s, 20,000-file plan < 4 s
#
# verify-full (needs python3 with Pillow, ffprobe, and require('playwright')
# with Chromium):
#   oracle     research/photosort/oracle.py: hashlib, Pillow EXIF, a regular
#              expression on the XMP, ffprobe on the videos, the names and the
#              modified times agree with the engine's scan; Pillow decodes the
#              photos to the committed thumbnails; the CLI zip checks out
#              (members are the originals, names carry the list's times,
#              DOS times)
#   e2e        apps/photosort/tests/e2e.js opens both pages from disk: the
#              album through the folder picker, times, names and sets from
#              Chromium's own decoding as golden.json says, the download equal
#              to the native ZIP and, with grouping off, to `photosort zip`
#              byte for byte; the option cases; "추천만 넣기"; writing into a
#              folder; the artifact page's sample through the downloads
#              capability; zero network requests, no console errors

SHELL := /bin/bash
CARGO ?= cargo
ROOT := ../..
APP := $(ROOT)/apps/photosort
WASM := $(ROOT)/target/wasm32-unknown-unknown/release/photosort.wasm
LOG := $(ROOT)/target/photosort-test.log

.PHONY: verify verify-full hygiene test wasm dist node oracle e2e

verify: hygiene test wasm dist node

hygiene:
	@grep -qx '#!\[deny(unsafe_code)\]' src/lib.rs || { echo 'photosort: src/lib.rs lacks #![deny(unsafe_code)]'; exit 1; }
	@test "$$(grep -rlw unsafe src --include=*.rs)" = "src/wasm.rs" || { echo 'photosort: unsafe outside src/wasm.rs'; exit 1; }
	@echo 'photosort: deny(unsafe_code), unsafe only in the wasm exports'

test:
	@mkdir -p $(ROOT)/target
	@$(CARGO) test -q -p photosort > $(LOG) 2>&1 || { tail -60 $(LOG); exit 1; }
	@echo "photosort: cargo test ok ($$(grep -c '^test result: ok' $(LOG)) suites: units, fixture album, docs)"

wasm:
	$(CARGO) build -q --release -p photosort --lib --target wasm32-unknown-unknown
	@echo "photosort: wasm32 build ok ($$(wc -c < $(WASM)) bytes before stripping)"

dist: wasm
	@python3 -I $(APP)/build.py --check

node: wasm
	@node $(APP)/tests/dist.test.js
	@node $(APP)/tests/dist.test.js --wasm $(WASM)

verify-full: verify oracle e2e

oracle:
	@python3 -I $(ROOT)/research/photosort/oracle.py

e2e:
	@node $(APP)/tests/e2e.js
