# maskcheck gate. Run from the repository root as `make verify.maskcheck`, or
# here as `make verify`.
#
# verify (quick, no network, no LibreOffice; about 35 s cold, 5 s warm on 4 vCPU):
#   hygiene   no_std + alloc, forbid(unsafe_code), no `unsafe` in src/
#   nostd     the library builds without std
#   wasm      the library builds for wasm32-unknown-unknown
#   test      cargo test --release:
#             - boxes: the 15 P32 fragments (opaque at JPEG quality 50/60/75/85/95,
#               semi-transparent 80/90/95/98 %, mosaic 8/12/16 px, blur 3/6 px,
#               unmasked): only the opaque ones are opaque, every kind named right
#             - find: the covers found with no box given (opaque, semi, mosaic)
#             - thumbnails: made before masking alarms, made after does not (also
#               letterboxed)
#             - fixtures: 17 PDF cases judged as P33's check() judged them: 9 traps
#               (black, white and semi-transparent boxes, a filled Square annotation,
#               an unapplied Redact, a box over a scan, an OCR layer over masked
#               pixels, LibreOffice's shape over text, an incremental save) and 8
#               quiet files (text removed, highlighter, pixels masked with and without
#               a box, a shaded table, Hancom-shaped gradient text and band, a
#               linearized file)
#             - clips: dropping the glyph clip or the band clip makes the Hancom
#               pages alarm; rules on hand-written logs
#             - difflib: 500 pairs give CPython's SequenceMatcher opcodes
#             - cli, robustness (malformed logs, odd images: no panic)
#   oracle    with python3 (+ Pillow, numpy for the images): the recorded difflib
#             cases re-derived and 300 fresh ones with a random seed checked live;
#             the image fixtures rebuilt from the P32 generator byte for byte
#
# verify-full (needs LibreOffice, reportlab, pypdf as well; about 90 s):
#   paintlogs the PDF fixtures rebuilt from the P33 builders and compared
#   sweep     100 P32 cards x 11 ways of masking through the CLI (research/maskcheck/imgsweep.py)

SHELL := /bin/bash
CARGO ?= cargo
PY ?= python3
ROOT := ../..
R := $(ROOT)/research/maskcheck
T := $(ROOT)/target/maskcheck-gate
BIN := $(ROOT)/target/release/maskcheck

.PHONY: verify verify-full hygiene nostd wasm test oracle paintlogs sweep

verify: hygiene nostd wasm test oracle

hygiene:
	@grep -qx '#!\[no_std\]' src/lib.rs || { echo 'maskcheck: src/lib.rs is not #![no_std]'; exit 1; }
	@grep -qx '#!\[forbid(unsafe_code)\]' src/lib.rs || { echo 'maskcheck: missing #![forbid(unsafe_code)]'; exit 1; }
	@if grep -rnw unsafe src --include=*.rs | grep -v 'forbid(unsafe_code)'; then echo 'maskcheck: unsafe in src/'; exit 1; fi
	@echo 'maskcheck: no_std, forbid(unsafe_code), no unsafe blocks'

nostd:
	$(CARGO) build -q -p maskcheck --lib --no-default-features

wasm:
	$(CARGO) build -q -p maskcheck --lib --no-default-features --target wasm32-unknown-unknown
	@echo 'maskcheck: wasm32-unknown-unknown no_std build ok'

test:
	@rm -rf $(T) && mkdir -p $(T)
	$(CARGO) test -q --release -p maskcheck -- --nocapture --test-threads 4 > $(T)/test.log 2>&1 || { tail -60 $(T)/test.log; exit 1; }
	@sed -nE 's/^\.*((boxes|find|thumbnails|robustness|fixtures|clips|rules|reader|difflib|long|cli): .*)/\1/p' $(T)/test.log

oracle:
	@if ! $(PY) -c 'import difflib' 2>/dev/null; then echo 'maskcheck: python3 not found: difflib oracle skipped'; exit 0; fi; \
	set -e; mkdir -p $(T); \
	$(PY) -I $(R)/difflib_cases.py | cmp -s - tests/data/difflib.jsonl || { echo 'maskcheck: tests/data/difflib.jsonl drifted from research/maskcheck/difflib_cases.py'; exit 1; }; \
	seed=$$RANDOM$$RANDOM; $(PY) -I $(R)/difflib_cases.py $$seed 300 > $(T)/difflib-live.jsonl; \
	MASKCHECK_DIFFLIB=$(T)/difflib-live.jsonl $(CARGO) test -q --release -p maskcheck --test revision difflib_oracle -- --nocapture 2>&1 | grep -E '^difflib:|panicked' | sed "s|opcodes (.*)|opcodes (seed $$seed, live CPython)|"
	@if ! $(PY) -c 'import PIL, numpy' 2>/dev/null; then echo 'maskcheck: Pillow/numpy not found: image fixture rebuild skipped'; exit 0; fi; \
	$(PY) -I $(R)/mk_images.py tests/data --check

verify-full: verify paintlogs sweep

paintlogs:
	@command -v soffice >/dev/null || { echo 'maskcheck: verify-full needs LibreOffice (soffice)'; exit 1; }
	$(PY) -I $(R)/mk_paintlogs.py tests/data --check 2>/dev/null

sweep:
	$(CARGO) build -q --release -p maskcheck
	$(PY) -I $(R)/imgsweep.py $(BIN) $(T)/sweep 100
