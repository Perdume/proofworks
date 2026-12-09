# doctext gates. Run from the repository root as `make verify.doctext`, or here as `make verify`.
#
#   make verify       quick gate (no network, no LibreOffice; about 25 s on 4 vCPU from a cold build):
#     hygiene         no_std, forbid(unsafe_code), no `unsafe` in src/
#                     (zero external dependencies is checked by the root Makefile)
#     nostd, wasm     the library builds without std, and for wasm32-unknown-unknown
#     test            cargo test (the test profile: optimized, integer overflow checks on):
#                     - fixtures: 43 readings of 15 documents in tests/data equal what a reader
#                       of the source sees: LibreOffice-saved DOCX and ODT and python-hwpx HWPX
#                       from research/doctext's random models, and hand-written DOCX (strict and
#                       UTF-16 too), HWPX and ODT with numbering, fields, tracked changes, hidden
#                       text, merged and nested cells, notes, text boxes, headers and footers, and
#                       one contract as DOCX and ODT with changes across paragraph boundaries
#                     - api: part lookup, detection, plain text, JSON UTF-16 offsets, errors,
#                       old formats; every fixture in 24 option sets keeps marks in bounds and
#                       the readings consistent (show minus deleted = accept, minus inserted =
#                       reject; keep minus hidden = drop)
#                     - robust: 4,000 damaged and rearranged packages without a panic, deep
#                       nesting on a 256 KiB stack, style and note cycles, repeat counts capped,
#                       XML reader limits
#                     - cli
#     oracle          when python3 has python-hwpx (skipped otherwise): 100 random HWPX
#                     documents (fresh seed) against the source model and python-hwpx's text
#   make verify-full  verify + the live oracles:
#     office          500 random documents (fresh seed) through LibreOffice headless as DOCX and
#                     ODT, in three readings of tracked changes (inside paragraphs and across
#                     them: inserted, deleted and joined paragraphs), against the source model,
#                     against LibreOffice's own text export of the same file, and for 200 of
#                     them against LibreOffice's own Accept All / Reject All (through UNO)
#     hwpx            300 random python-hwpx documents (fresh seed)
#     fuzz            100,000 damaged packages with a random seed
#   make fixtures     rewrite tests/data (hand-written fixtures, and the oracles' seed 20261209)
SHELL := /bin/bash
.SHELLFLAGS := -o pipefail -c
CARGO ?= cargo
PY ?= python3
ROOT := ../..
R := $(ROOT)/research/doctext
BIN := $(ROOT)/target/release/doctext
LOG := $(ROOT)/target/doctext-test.log
WORK := $(ROOT)/target/doctext-oracle

.PHONY: verify verify-full hygiene nostd wasm test oracle office hwpx fuzz fixtures

verify: hygiene nostd wasm test oracle

hygiene:
	@grep -qx '#!\[no_std\]' src/lib.rs || { echo 'doctext: src/lib.rs is not #![no_std]'; exit 1; }
	@grep -qx '#!\[forbid(unsafe_code)\]' src/lib.rs || { echo 'doctext: missing #![forbid(unsafe_code)]'; exit 1; }
	@if grep -rnwE 'unsafe' src --include=*.rs | grep -v 'forbid(unsafe_code)'; then echo 'doctext: unsafe in src/'; exit 1; fi
	@echo 'doctext: no_std, forbid(unsafe_code), no unsafe blocks'

nostd:
	$(CARGO) build -q -p doctext --lib --no-default-features

wasm:
	$(CARGO) build -q -p doctext --lib --no-default-features --target wasm32-unknown-unknown
	@echo 'doctext: wasm32-unknown-unknown no_std build ok'

test:
	@mkdir -p $(ROOT)/target
	$(CARGO) test -q -p doctext -- --nocapture --test-threads 4 > $(LOG) 2>&1 || { tail -60 $(LOG); exit 1; }
	@grep -oE '^\.*(fixtures|api|robust|cli):.*' $(LOG) | sed 's/^\.*//'
	@grep -E '^test result' $(LOG) | awk '{p+=$$4; f+=$$6} END {print "doctext: " p " tests passed, " f " failed"}'

has_hwpx = $(PY) -c 'import hwpx' 2>/dev/null

oracle:
	@if ! $(has_hwpx); then echo 'doctext: python3 with python-hwpx not found, HWPX oracle skipped'; exit 0; fi; \
	$(CARGO) build -q --release -p doctext && \
	$(PY) $(R)/hwpx_oracle.py $(BIN) $(WORK)-hwpx-quick --n 100 | tail -1

verify-full: verify office hwpx fuzz

office:
	@command -v soffice >/dev/null || command -v libreoffice >/dev/null || { echo 'doctext: verify-full needs LibreOffice (soffice)'; exit 1; }
	$(CARGO) build -q --release -p doctext
	$(PY) $(R)/oracle.py $(BIN) $(WORK)-office --n 500 --uno 200 | tail -1

hwpx:
	@$(has_hwpx) || { echo 'doctext: verify-full needs python3 with python-hwpx'; exit 1; }
	$(CARGO) build -q --release -p doctext
	$(PY) $(R)/hwpx_oracle.py $(BIN) $(WORK)-hwpx --n 300 | tail -1

fuzz:
	@DOCTEXT_FUZZ=100000 DOCTEXT_SEED=$$RANDOM$$RANDOM $(CARGO) test -q -p doctext --test robust damaged -- --nocapture 2>&1 | grep -oE 'robust: .*|FAILED|panicked.*'

fixtures:
	$(CARGO) build -q --release -p doctext
	$(PY) $(R)/hand.py tests/data
	$(PY) $(R)/oracle.py $(BIN) $(WORK)-fixtures --n 3 --seed 20261209 --fixtures tests/data --keep 3
	$(PY) $(R)/hwpx_oracle.py $(BIN) $(WORK)-hwpx-fixtures --n 3 --seed 20261209 --fixtures tests/data --keep 3
