# docxwrite gates. Run from the repository root as `make verify.docxwrite`, or here as `make verify`.
#
#   make verify       quick gate (no network, no LibreOffice; about 30 s on 4 vCPU from a cold build):
#     hygiene         no_std, forbid(unsafe_code), no `unsafe` in src/
#                     (zero external dependencies is checked by the root Makefile)
#     nostd, wasm     the library builds without std, and for wasm32-unknown-unknown
#     test            cargo test --release:
#                     - roundtrip: 1,000 seeded random documents (three presets, both list
#                       number styles, links with and without the address, lists 11 deep,
#                       touching tables, page breaks before tables) -> parts -> package and
#                       schema-order rules (check.rs) hold, and the body read back from the XML
#                       with styles, numbering and relationships resolved (readback.rs) equals
#                       the outline the model predicts (outline.rs); 20,000 nested quotes and
#                       lists written on a 256 KiB stack
#                     - escape: every BMP scalar value and astral samples through runs; 3,000
#                       documents with hostile strings in every field and font name
#                     - json: 1,000 documents through JSON and back; 50,000 mutated inputs
#                     - check: 32 kinds of broken package each reported; XML reader refusals;
#                       3,000 damaged parts and 8,000 damaged ZIPs without a panic
#                     - fixtures: the demo document in three presets equals the recorded XML
#                       in tests/data/expected/ byte for byte
#                     - cli
#     oracle          when python3 has python-docx and lxml (skipped otherwise): 200 random
#                     documents (fresh seed) open in Python's zipfile, lxml and python-docx with
#                     the model's paragraph and table counts
#   make verify-full  verify + the live oracles:
#     office          2,000 random documents (fresh seed) and the demo in four looks through
#                     LibreOffice headless (HTML and text) and the ECMA-376 transitional schema
#                     (wml.xsd, fetched once and pinned by SHA-256): heading levels and numbers,
#                     list depth, kind and numbers, table rows / columns / header / cells, every
#                     paragraph's text and page breaks equal research/docxwrite/oracle.py's
#                     independent reading of the model
#     fuzz            100,000 damaged parts with a random seed
SHELL := /bin/bash
CARGO ?= cargo
PY ?= python3
ROOT := ../..
R := $(ROOT)/research/docxwrite
BIN := $(ROOT)/target/release/docxwrite
LOG := $(ROOT)/target/docxwrite-test.log
WORK := $(ROOT)/target/docxwrite-oracle
XSD := $(ROOT)/target/docxwrite-xsd

.PHONY: verify verify-full hygiene nostd wasm test oracle office fuzz

verify: hygiene nostd wasm test oracle

hygiene:
	@grep -qx '#!\[no_std\]' src/lib.rs || { echo 'docxwrite: src/lib.rs is not #![no_std]'; exit 1; }
	@grep -qx '#!\[forbid(unsafe_code)\]' src/lib.rs || { echo 'docxwrite: missing #![forbid(unsafe_code)]'; exit 1; }
	@if grep -rnwE 'unsafe' src --include=*.rs | grep -v 'forbid(unsafe_code)'; then echo 'docxwrite: unsafe in src/'; exit 1; fi
	@echo 'docxwrite: no_std, forbid(unsafe_code), no unsafe blocks'

nostd:
	$(CARGO) build -q -p docxwrite --lib --no-default-features

wasm:
	$(CARGO) build -q -p docxwrite --lib --no-default-features --target wasm32-unknown-unknown
	@echo 'docxwrite: wasm32-unknown-unknown no_std build ok'

test:
	@mkdir -p $(ROOT)/target
	$(CARGO) test -q --release -p docxwrite -- --nocapture --test-threads 4 > $(LOG) 2>&1 || { tail -60 $(LOG); exit 1; }
	@grep -oE '^\.*(roundtrip|escape|json|check|fixtures|cli):.*' $(LOG) | sed 's/^\.*//'
	@grep -E '^test result' $(LOG) | awk '{p+=$$4; f+=$$6} END {print "docxwrite: " p " tests passed, " f " failed"}'

has_docx = $(PY) -c 'import docx, lxml' 2>/dev/null

oracle:
	@if ! $(has_docx); then echo 'docxwrite: python3 with python-docx and lxml not found, oracle skipped'; exit 0; fi; \
	$(CARGO) build -q --release -p docxwrite && \
	$(PY) $(R)/oracle.py $(BIN) $(WORK)-quick --n 200 --no-office

verify-full: verify office fuzz

office:
	@$(has_docx) || { echo 'docxwrite: verify-full needs python3 with python-docx and lxml'; exit 1; }
	@command -v soffice >/dev/null || command -v libreoffice >/dev/null || { echo 'docxwrite: verify-full needs LibreOffice (soffice)'; exit 1; }
	$(CARGO) build -q --release -p docxwrite
	$(PY) $(R)/oracle.py $(BIN) $(WORK) --n 2000 --xsd $(XSD)
	$(PY) $(R)/oracle.py $(BIN) $(WORK)-demo --fixtures tests/data --xsd $(XSD)

fuzz:
	DOCXWRITE_FUZZ=100000 DOCXWRITE_SEED=$$RANDOM$$RANDOM $(CARGO) test -q --release -p docxwrite --test check damaged -- --nocapture 2>&1 | grep -oE 'check: .*|FAILED|panicked.*'
