# ooxml gates. Run from the repository root as `make verify.ooxml`, or here as `make verify`.
#
#   make verify       quick gate (no network, no LibreOffice; about 20 s on 4 vCPU):
#     hygiene         no_std, forbid(unsafe_code), no `unsafe` in src/
#                     (zero external dependencies is checked by the root Makefile)
#     nostd, wasm     the library builds without std, and for wasm32-unknown-unknown
#     test            cargo test --release:
#                     - roundtrip: 10,000 workbooks of adversarial tables (control characters,
#                       literal _x000D_, CR/LF/tab, leading and trailing spaces, emoji, NFD
#                       Hangul, 15-digit numbers) written and read back with 0 mismatches;
#                       every part well-formed; ST_Xstring escaping of 100,000 strings
#                       decodes back exactly; 100,000 canonical numbers survive an f64
#                       round trip with their digits; output is deterministic
#                     - limits: 32,767-unit cells cut and reported, 16,384 columns, a sheet of
#                       1,048,581 data rows split with the header repeated, sheet names Excel
#                       refuses renamed and reported, styles (bold frozen header, text
#                       columns, exact number formats, filter), throughput
#                     - styles: per-cell looks (fill, bold, text format) land where asked, plain
#                       looks write the same bytes as push_row, split sheets repeat header looks
#   make verify-full  verify + the same kind of tables re-read by real readers: 10,000 tables
#                     in 100 workbooks zipped with Python zipfile, then openpyxl 3.1 and
#                     LibreOffice (CSV export as shown, and a re-save as .xlsx for cell types)
#                     must return every cell; the only allowed differences are the two
#                     reader gaps in FINDINGS.md, each predicted exactly by a model of that
#                     reader (research/ooxml/oracle.py); and every cell look (4 fills x bold x
#                     text format) read back by openpyxl and through a LibreOffice re-save
#                     (research/ooxml/looks_check.py)
SHELL := /bin/bash
CARGO ?= cargo
PY ?= python3
ROOT := ../..
R := $(ROOT)/research/ooxml
GATE := /tmp/ooxml-gate
LOG := $(ROOT)/target/ooxml-test.log

.PHONY: verify verify-full hygiene nostd wasm test oracle looks

verify: hygiene nostd wasm test

hygiene:
	@grep -qx '#!\[no_std\]' src/lib.rs || { echo 'ooxml: src/lib.rs is not #![no_std]'; exit 1; }
	@grep -qx '#!\[forbid(unsafe_code)\]' src/lib.rs || { echo 'ooxml: missing #![forbid(unsafe_code)]'; exit 1; }
	@if grep -rnwE 'unsafe' src --include=*.rs | grep -v 'forbid(unsafe_code)'; then echo 'ooxml: unsafe in src/'; exit 1; fi
	@echo 'ooxml: no_std, forbid(unsafe_code), no unsafe blocks'

nostd:
	$(CARGO) build -q -p ooxml --lib --no-default-features

wasm:
	$(CARGO) build -q -p ooxml --lib --no-default-features --target wasm32-unknown-unknown
	@echo 'ooxml: wasm32-unknown-unknown no_std build ok'

test:
	@mkdir -p $(ROOT)/target
	$(CARGO) test -q --release -p ooxml -- --nocapture --test-threads 4 > $(LOG) 2>&1 || { tail -60 $(LOG); exit 1; }
	@grep -oE '^\.*(roundtrip|limits|styles):.*' $(LOG) | sed 's/^\.*//'
	@grep -E '^test result' $(LOG) | awk '{p+=$$4; f+=$$6} END {print "ooxml: " p " tests passed, " f " failed"}'

verify-full: verify oracle looks

oracle:
	@rm -rf $(GATE) && mkdir -p $(GATE)
	$(CARGO) run -q --release -p ooxml --example adversarial -- $(GATE) 100 100 2026
	$(PY) $(R)/oracle.py $(GATE)

looks:
	@rm -rf $(GATE)-looks
	$(CARGO) run -q --release -p ooxml --example looks -- $(GATE)-looks
	$(PY) $(R)/looks_check.py $(GATE)-looks
