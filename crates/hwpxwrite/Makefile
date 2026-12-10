# hwpxwrite gates. Run from the repository root as `make verify.hwpxwrite`, or here as `make verify`.
#
#   make verify       quick gate (no network; about 25 s on 4 vCPU from a cold build):
#     hygiene         no_std, forbid(unsafe_code), no `unsafe` in src/
#                     (zero external dependencies is checked by the root Makefile)
#     nostd, wasm     the library builds without std, and for wasm32-unknown-unknown
#     test            cargo test --release:
#                     - roundtrip: 1,000 seeded random documents (three presets, both list
#                       number styles, links with and without the address) -> parts ->
#                       package rules (check.rs) hold, and the body read back from the XML
#                       (readback.rs) equals the outline the model predicts (outline.rs)
#                     - additions: merged cells, cells holding blocks and nested tables,
#                       aligned paragraphs, run size and font, pictures in BinData
#                     - escape: every BMP code point and astral samples through runs; 3,000
#                       hostile strings in title, headings, runs, links, code, cells, fonts
#                     - json: 1,000 documents through JSON and back; 50,000 mutated inputs
#                     - check: 19 kinds of broken package each reported; XML reader refusals
#                       and 20,000 damaged parts without a panic
#                     - fixtures: tests/data/demo-{basic,report,gongmun}.hwpx byte-identical
#                     - cli
#     oracle          when python-hwpx 7.3.1 is installed (skipped otherwise): 100 random
#                     documents through the python-hwpx oracle, and the committed demo files
#                     read exactly as recorded in tests/data/*.oracle.txt
#   make verify-full  verify + the oracle on 1,000 random documents (installs python-hwpx
#                     7.3.1 into /tmp/hwpxwrite-venv when missing): for each, ZIP entry rules,
#                     python-hwpx validate_package, OWPML schema validation, editor open
#                     safety and id integrity without a single issue, and python-hwpx's
#                     reading (paragraph kinds, list numbering, tables, links, text, the
#                     look of every body character) equal to the model, computed
#                     independently in research/hwpxwrite/oracle.py
SHELL := /bin/bash
CARGO ?= cargo
ROOT := ../..
R := $(ROOT)/research/hwpxwrite
BIN := $(ROOT)/target/release/hwpxwrite
LOG := $(ROOT)/target/hwpxwrite-test.log
WORK := $(ROOT)/target/hwpxwrite-oracle

.PHONY: verify verify-full hygiene nostd wasm test oracle oracle-full

verify: hygiene nostd wasm test oracle

hygiene:
	@grep -qx '#!\[no_std\]' src/lib.rs || { echo 'hwpxwrite: src/lib.rs is not #![no_std]'; exit 1; }
	@grep -qx '#!\[forbid(unsafe_code)\]' src/lib.rs || { echo 'hwpxwrite: missing #![forbid(unsafe_code)]'; exit 1; }
	@if grep -rnwE 'unsafe' src --include=*.rs | grep -v 'forbid(unsafe_code)'; then echo 'hwpxwrite: unsafe in src/'; exit 1; fi
	@echo 'hwpxwrite: no_std, forbid(unsafe_code), no unsafe blocks'

nostd:
	$(CARGO) build -q -p hwpxwrite --lib --no-default-features

wasm:
	$(CARGO) build -q -p hwpxwrite --lib --no-default-features --target wasm32-unknown-unknown
	@echo 'hwpxwrite: wasm32-unknown-unknown no_std build ok'

test:
	@mkdir -p $(ROOT)/target
	$(CARGO) test -q --release -p hwpxwrite -- --nocapture --test-threads 4 > $(LOG) 2>&1 || { tail -60 $(LOG); exit 1; }
	@grep -oE '^\.*(roundtrip|additions|escape|json|check|fixtures):.*' $(LOG) | sed 's/^\.*//'
	@grep -E '^test result' $(LOG) | awk '{p+=$$4; f+=$$6} END {print "hwpxwrite: " p " tests passed, " f " failed"}'

oracle:
	@$(CARGO) build -q --release -p hwpxwrite
	@rm -rf $(WORK) && $(R)/oracle.sh $(BIN) $(WORK) --n 100
	@$(R)/oracle.sh $(BIN) $(WORK) --fixtures tests/data

verify-full: verify oracle-full

oracle-full:
	@$(CARGO) build -q --release -p hwpxwrite
	@rm -rf $(WORK) && $(R)/oracle.sh --need $(BIN) $(WORK) --n 1000
	@$(R)/oracle.sh --need $(BIN) $(WORK) --fixtures tests/data
