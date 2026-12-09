# lockkit gate. Run from the repository root as `make verify.lockkit`, or here
# as `make verify`.
#
# verify (quick, no network, no LibreOffice; about 25 s warm on 4 vCPU):
#   hygiene   no_std + alloc, forbid(unsafe_code), no `unsafe` in src/
#   wasm      the library builds for wasm32-unknown-unknown without std
#   test      cargo test --release:
#             - primitives: FIPS-197, SP 800-38A, FIPS 180-4 / RFC 1321,
#               RFC 2202 / 4231, RFC 6070, RFC 6229, RFC 4648 (307 vectors)
#             - Office: 2 Agile + 1 Standard file from Microsoft Office
#               (msoffcrypto-tool's test set) and 1 from LibreOffice opened to
#               the recorded SHA-256; lock (ASCII and Korean passwords) and
#               reopen; HMAC catches changed bytes; DataSpaces bytes
#             - zip: libarchive's WinZip AES archives (AES-128/256, deflate,
#               stored, 1.4 MB) and Info-ZIP ZipCrypto archives; known answers
#               from Python; lock and reopen through zipkit
#             - PDF: pypdf R2-R6, Korean passwords, owner-only restrictions,
#               LibreOffice RC4 opened through pdfpages; lock with AES-256 and
#               AES-128 through pdfpages and reopen
#             - mutated inputs of every format without a panic
#   oracle    with python3 (+ cryptography, pypdf, poppler when installed):
#             - every fixture's recorded facts recomputed by independent
#               Python implementations (office_oracle.py, zip_oracle.py) and
#               by poppler (pdf_oracle.py facts)
#             - every zip and PDF the tests locked opened by the Python
#               implementation, poppler (pdfinfo, pdftotext) and pypdf;
#               wrong passwords refused
#
# verify-full (adds LibreOffice, Node, network; about 2 minutes):
#   libreoffice  LibreOffice opens the Office files the tests locked (ASCII
#                and Korean passwords) with the cell values of the original,
#                and refuses a wrong password
#   regenerate   rebuild the PDF fixtures with pypdf and LibreOffice and the
#                LibreOffice-locked workbook; schemes and texts must not drift;
#                the libarchive archives must equal libarchive's current .uu files
#   long         RFC 6070's 16,777,216-round PBKDF2 vector
#   wasm-speed   SHA-512 x 100,000 in WebAssembly under Node must stay < 0.5 s

SHELL := /bin/bash
CARGO ?= cargo
PY ?= python3
ROOT := ../..
R := $(ROOT)/research/lockkit
T := $(ROOT)/target/lockkit-gate
D := tests/data

.PHONY: verify verify-full hygiene wasm test oracle libreoffice regenerate long wasm-speed

verify: hygiene wasm test oracle

hygiene:
	@grep -qx '#!\[no_std\]' src/lib.rs || { echo 'lockkit: src/lib.rs is not #![no_std]'; exit 1; }
	@grep -qx '#!\[forbid(unsafe_code)\]' src/lib.rs || { echo 'lockkit: missing #![forbid(unsafe_code)]'; exit 1; }
	@! grep -rnw unsafe src --include=*.rs || { echo 'lockkit: unsafe in src/'; exit 1; }
	@echo 'lockkit: no_std, forbid(unsafe_code), no unsafe blocks'

wasm:
	$(CARGO) build -q -p lockkit --lib --no-default-features --target wasm32-unknown-unknown
	@echo 'lockkit: wasm32-unknown-unknown no_std build ok'

test:
	@rm -rf $(T) && mkdir -p $(T)/dump
	LOCKKIT_DUMP=$(abspath $(T))/dump $(CARGO) test -q --release -p lockkit -- --nocapture > $(T)/test.log 2>&1 || { tail -60 $(T)/test.log; exit 1; }
	@grep -oE '(aes|hashes|rc4|base64|rng|pbkdf2|office [a-z]+|zip [a-z ]+|pdf [a-z]+): .*' $(T)/test.log | sort

oracle:
	@if ! command -v $(PY) >/dev/null || ! $(PY) -c 'import cryptography' 2>/dev/null; then echo 'lockkit: python3 with cryptography not found, live oracles skipped'; exit 0; fi; \
	set -e; \
	$(PY) $(R)/office_oracle.py facts $(D)/office | sed 's/^/  /'; \
	$(PY) $(R)/zip_oracle.py facts $(D)/zip | sed 's/^/  /'; \
	$(PY) $(R)/zip_oracle.py check $(T)/dump; \
	for f in $(T)/dump/engine-agile*.xlsx; do $(PY) $(R)/office_oracle.py open $$f "$$(cat $$f.pw)" $$f.plain >/dev/null; cmp -s $$f.plain $(D)/office/lo-plain.xlsx; done; \
	echo 'office oracle: the Python implementation opens the files lockkit locked to the original bytes'; \
	if command -v pdfinfo >/dev/null && $(PY) -c 'import pypdf' 2>/dev/null; then \
	  $(PY) $(R)/pdf_oracle.py facts $(D)/pdf | sed 's/^/  /'; \
	  $(PY) $(R)/pdf_oracle.py check $(T)/dump $(D)/pdf/plain.pdf; \
	else echo 'lockkit: poppler or pypdf not found, PDF oracle skipped'; fi

verify-full: verify libreoffice regenerate long wasm-speed

libreoffice:
	@for f in $(T)/dump/engine-agile*.xlsx; do $(PY) $(R)/office_oracle.py lo $$f "$$(cat $$f.pw)" $(D)/office/lo-plain.xlsx || exit 1; done

regenerate:
	@rm -rf $(T)/regen && mkdir -p $(T)/regen/pdf $(T)/regen/office $(T)/regen/zip
	@$(PY) $(R)/make_pdf_fixtures.py $(T)/regen/pdf > /dev/null
	@diff <(cut -f1-6 $(D)/pdf/facts.tsv | grep -v '^#') <(cut -f1-6 $(T)/regen/pdf/facts.tsv | grep -v '^#') \
	  || { echo 'lockkit: regenerated PDF fixtures differ in revision or text (fixture drift)'; exit 1; }
	@$(PY) $(R)/pdf_oracle.py facts $(T)/regen/pdf > /dev/null
	@echo 'lockkit: PDF fixtures regenerated by pypdf and LibreOffice match the recorded revisions and texts'
	@$(PY) $(R)/make_office_fixtures.py $(T)/regen/office > /dev/null
	@$(PY) $(R)/office_oracle.py open $(T)/regen/office/lo-standard.xlsx 900101 $(T)/regen/office/lo.zip | grep -q 'Standard-128-SHA1-50000' \
	  || { echo 'lockkit: LibreOffice no longer locks with Standard AES-128 (fixture drift)'; exit 1; }
	@echo 'lockkit: LibreOffice still locks workbooks with Standard encryption (AES-128, SHA-1 x 50,000)'
	@$(PY) $(R)/fetch_libarchive.py $(T)/regen/zip && for f in $(T)/regen/zip/*.zip; do cmp $$f $(D)/zip/$$(basename $$f) || exit 1; done \
	  && echo 'lockkit: libarchive WinZip AES fixtures equal the upstream .uu files'

long:
	$(CARGO) test -q --release -p lockkit --test primitives -- --ignored --nocapture 2>&1 | grep -E '^pbkdf2:|FAILED|panicked'

wasm-speed:
	@cd $(R)/wasmbench && $(CARGO) build -q --release --target wasm32-unknown-unknown --target-dir $(abspath $(ROOT))/target/lockkit-wasmbench
	@node $(R)/wasmbench/bench.mjs $(abspath $(ROOT))/target/lockkit-wasmbench/wasm32-unknown-unknown/release/lockkit_wasmbench.wasm
