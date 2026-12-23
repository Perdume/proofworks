# pdfpages gate. Run from the repository root as `make verify.pdfpages`, or here
# as `make verify`.
#
# verify (quick, no network, no LibreOffice; about 25 s cold, 10 s warm on 4 vCPU):
#   hygiene   no_std + alloc, forbid(unsafe_code), no `unsafe` in src/
#   nostd     the library builds without std
#   wasm      the library builds for wasm32-unknown-unknown
#   test      cargo test --release:
#             - 18 fixtures (LibreOffice, pypdf, reportlab, hand-made cross-reference
#               streams, object streams, a hybrid file, 2- and 3-revision incremental
#               saves with tables and with streams, a linearized file, every filter,
#               named destinations, wrong offsets, RC4, truncated, not a PDF): page
#               count, turn and boxes = what pypdf 6.17 read (tests/data/expect.tsv),
#               refusals as pypdf/poppler refuse
#             - revisions: each revision of tests/data/revisions.tsv opens with the
#               page count pypdf reads in bytes[:end]; a linearized file is 1 revision
#             - assemble: every fixture page merged and reread (boxes, turns, content
#               equal), every page split alone, turns, reorder, duplicates, usage errors;
#               named destinations made explicit, links to dropped pages made inert
#             - read API: inherited page entries, resolve, page_contents, every filter
#             - images: reportlab's JPEG drawn 3 times (once in a form) and PNG listed
#               with their drawn sizes; both replaced and reread; photos listed as put in
#             - encryption hooks: a toy XOR round trip through assemble_with/open_with,
#               and pypdf's real RC4-128 file decrypted through the hook = its source
#             - filters: inflate = zipkit's inflate on zipkit's deflate at levels 0-9;
#               LZW (both EarlyChange), ASCII85, ASCIIHex, RunLength, PNG and TIFF
#               predictors round trips
#             - robustness: every truncation (300 cuts per fixture), 6,000 seeded
#               mutations, 11 traps (cycles, lying lengths, huge counts, deep nesting),
#               a deflate bomb; no panic, peak heap <= 24x input + 2 MiB
#   oracle    with python3 + pypdf + Pillow + poppler-utils (research/pdfpages/oracle.py):
#             info, contents, font streams, merge (= pdfunite), split (= pdfseparate),
#             turns, links, photos (JPEG bytes, PNG pixels, CMYK colour), images,
#             replace, revisions, judged by the live readers
#
# verify-full (needs LibreOffice and reportlab as well; about 60 s):
#   fixtures  rebuild every fixture: pypdf and poppler must still read them as
#             expect.tsv and revisions.tsv say
#   fuzz      300,000 mutated files with a random seed

SHELL := /bin/bash
CARGO ?= cargo
PY ?= python3
ROOT := ../..
R := $(ROOT)/research/pdfpages
T := $(ROOT)/target/pdfpages-gate
BIN := $(ROOT)/target/release/pdfpages

.PHONY: verify verify-full hygiene nostd wasm test oracle fixtures fuzz

verify: hygiene nostd wasm test oracle

hygiene:
	@grep -qx '#!\[no_std\]' src/lib.rs || { echo 'pdfpages: src/lib.rs is not #![no_std]'; exit 1; }
	@grep -qx '#!\[forbid(unsafe_code)\]' src/lib.rs || { echo 'pdfpages: missing #![forbid(unsafe_code)]'; exit 1; }
	@if grep -rnw unsafe src --include=*.rs | grep -v 'forbid(unsafe_code)'; then echo 'pdfpages: unsafe in src/'; exit 1; fi
	@echo 'pdfpages: no_std, forbid(unsafe_code), no unsafe blocks'

nostd:
	$(CARGO) build -q -p pdfpages --lib --no-default-features

wasm:
	$(CARGO) build -q -p pdfpages --lib --no-default-features --target wasm32-unknown-unknown
	@echo 'pdfpages: wasm32-unknown-unknown no_std build ok'

test:
	@rm -rf $(T) && mkdir -p $(T)
	$(CARGO) test -q --release -p pdfpages -- --nocapture --test-threads 2 > $(T)/test.log 2>&1 || { tail -60 $(T)/test.log; exit 1; }
	@sed -nE 's/^\.*((fixtures|revisions|assemble|images|encryption|filters|robustness|traps): .*)/\1/p' $(T)/test.log

# One command for `!`: written as `a && b && c`, `! $(has_oracle)` negated only the
# first test, so without pypdf (the GitHub runner) the oracle ran anyway and died.
has_oracle = { $(PY) -c 'import pypdf, PIL' && command -v pdftotext && command -v pdfunite; } >/dev/null 2>&1

oracle:
	@if ! $(has_oracle); then echo 'pdfpages: python3 with pypdf + Pillow, or poppler-utils, not found: live reader oracle skipped'; exit 0; fi; \
	set -e; \
	$(CARGO) build -q --release -p pdfpages; \
	$(PY) $(R)/oracle.py tests/data $(BIN) $(T)/oracle

verify-full: verify fixtures fuzz

fixtures:
	@command -v soffice >/dev/null || { echo 'pdfpages: verify-full needs LibreOffice (soffice)'; exit 1; }
	$(PY) $(R)/make_fixtures.py tests/data --check

fuzz:
	PDFPAGES_FUZZ=300000 PDFPAGES_SEED=$$RANDOM$$RANDOM $(CARGO) test -q --release -p pdfpages --test robust truncations -- --nocapture 2>&1 | grep -oE 'robustness: .*|FAILED|panicked.*'
