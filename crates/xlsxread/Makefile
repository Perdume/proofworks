# xlsxread gates. Run from the repository root as `make verify.xlsxread`, or here as `make verify`.
#
#   make verify       quick gate (no network, no LibreOffice; about 30 s cold on 4 vCPU):
#     hygiene         no_std, forbid(unsafe_code), no `unsafe` in src/
#                     (zero external dependencies is checked by the root Makefile)
#     nostd, wasm     the library builds without std, and for wasm32-unknown-unknown
#     test            cargo test --release:
#                     - unit: XML parser, dates (1900-02-29, 1904), 15-digit rounding, General,
#                       about 90 number format cases, shared formula moves
#                     - fixtures: 6 workbooks (hand-written XML: x: prefix, no r, inline and
#                       rich text, phonetic runs, _xHHHH_, t="d"/"str"/"b"/"e", shared and
#                       array formulas, 1904, Strict OOXML, a UTF-16 part, Korean built-in
#                       formats, odd package paths; sheetform's merged order sheet) equal to
#                       their reviewed JSON; 60 oracle workbooks hash to their recorded output
#                     - oracle: 6,240 recorded cells of 30 openpyxl workbooks and their
#                       LibreOffice re-saves show what LibreOffice shows, or the recorded
#                       text where a documented difference applies
#                     - ooxml writer: 400 workbooks written by the workspace's ooxml crate
#                       (adversarial text, 15-digit numbers, text columns, styled cells)
#                       read back exactly
#                     - robust: 30,000 mutated workbooks without a panic, 260,000 random
#                       format/value pairs, size limits, 4x input = about 4x time
#   make verify-full  verify, then
#     oracle          2,000 random workbooks (research/xlsxread/gen.py, seed 3) compared
#                     cell by cell with openpyxl 3.1.5 and LibreOffice (values, formulas,
#                     merged ranges, sheet states, shown text, and LibreOffice's re-saves);
#                     every difference must be a documented kind (research/xlsxread/oracle.py)
#     drift           the recorded subset and the hand-written fixtures regenerate identically
SHELL := /bin/bash
CARGO ?= cargo
PY ?= python3
ROOT := ../..
R := $(ROOT)/research/xlsxread
BIN := $(ROOT)/target/release/xlsxread
W ?= /tmp/xlsxread-full
LOG := $(ROOT)/target/xlsxread-test.log

.PHONY: verify verify-full hygiene nostd wasm test oracle drift

verify: hygiene nostd wasm test

hygiene:
	@grep -qx '#!\[no_std\]' src/lib.rs || { echo 'xlsxread: src/lib.rs is not #![no_std]'; exit 1; }
	@grep -qx '#!\[forbid(unsafe_code)\]' src/lib.rs || { echo 'xlsxread: missing #![forbid(unsafe_code)]'; exit 1; }
	@if grep -rnwE 'unsafe' src --include=*.rs | grep -v 'forbid(unsafe_code)'; then echo 'xlsxread: unsafe in src/'; exit 1; fi
	@echo 'xlsxread: no_std, forbid(unsafe_code), no unsafe blocks'

nostd:
	$(CARGO) build -q -p xlsxread --lib --no-default-features

wasm:
	$(CARGO) build -q -p xlsxread --lib --no-default-features --target wasm32-unknown-unknown
	@echo 'xlsxread: wasm32-unknown-unknown no_std build ok'

test:
	@mkdir -p $(ROOT)/target
	$(CARGO) test -q --release -p xlsxread -- --nocapture --test-threads 4 > $(LOG) 2>&1 || { tail -60 $(LOG); exit 1; }
	@grep -oE '(fixtures|oracle|ooxml writer|robust):.*' $(LOG)
	@grep -E '^test result' $(LOG) | awk '{p+=$$4; f+=$$6} END {print "xlsxread: " p " tests passed, " f " failed"}'

verify-full: verify oracle drift

# gen.py replaces the workbooks in its output folder; oracle.py clears its LibreOffice folders
oracle:
	$(CARGO) build -q --release -p xlsxread
	$(PY) $(R)/gen.py $(W)/corpus 2000 3
	$(PY) $(R)/oracle.py $(BIN) $(W)/corpus $(W)/work

drift:
	$(CARGO) build -q --release -p xlsxread
	$(PY) $(R)/gen.py $(W)/sub 30 9
	$(PY) $(R)/oracle.py $(BIN) $(W)/sub $(W)/subwork --record $(W)/rec > /dev/null
	diff -q $(W)/rec/expected.tsv tests/data/oracle/expected.tsv
	$(PY) $(R)/handmade.py $(W)/hand
	@for f in $(W)/hand/*.xlsx; do cmp -s $$f tests/data/$$(basename $$f) || { echo "xlsxread: $$(basename $$f) differs from handmade.py's output"; exit 1; }; done
	@echo 'xlsxread: recorded oracle subset and hand-written fixtures regenerate identically'
