# tplfill gates. Run from the repository root as `make verify.tplfill`, or here as `make verify`.
#
#   make verify       quick gate (no network; about 15 s on 4 vCPU from a warm build, 45 s cold):
#     hygiene         no_std, forbid(unsafe_code), no `unsafe` in src/
#                     (zero external dependencies is checked by the root Makefile)
#     nostd, wasm     the library builds without std, and for wasm32-unknown-unknown
#     corpus          with python3: research/tplfill/mkcorpus.py rebuilds the 12 hand-written
#                     templates of tests/data byte for byte (7 Word, 5 Hangul)
#     test            cargo test --release:
#                     - corpus: 19 templates (the 12 above and the 7 Word ones saved again by
#                       LibreOffice) x 300 people with XML specials, quotes, line breaks, tabs
#                       and emoji in their values: every expected key and kind found; every
#                       file well-formed, its package complete (OPC relationships and content
#                       types; hwpxwrite's HWPX rules, object ids unique), no `{{` or «field»
#                       left, every value and every promised paragraph read back by doctext,
#                       pictures in, Hangul preview text rewritten, stale thumbnails gone
#                     - combine: the same 19 x 300 as one file each: every value read back, a
#                       section (Word) or page break (Hangul) and page number 1 per person,
#                       drawing, bookmark and object ids unique
#                     - naive: what per-run find-and-replace fills on the same templates
#                     - cases: formats, cuts, tracked changes, MERGEFIELD switches, content
#                       controls, missing and empty values, what is not a placeholder
#                     - fuzz: 4,000 mutated templates (half kept well-formed) and 4,000
#                       random parts: no panic, a well-formed template always gives
#                       well-formed files
#                     - cli
#   make verify-full  verify + the LibreOffice oracle (research/tplfill/oracle.py: 14 Word
#                     templates x 300 people combined and printed to PDF, pages = people x
#                     template pages, every promised paragraph on its person's pages, one
#                     picture per person and key; Hangul files parsed by expat), the wasm32
#                     timing (300 .docx files filled and zipped in under 1 s), and the fuzz
#                     run on 200,000 templates with a fresh seed
SHELL := /bin/bash
CARGO ?= cargo
PY ?= python3
ROOT := ../..
R := $(ROOT)/research/tplfill
T := $(ROOT)/target/tplfill-gate
BIN := $(ROOT)/target/release/tplfill
HWPX_BASE := $(ROOT)/crates/hwpxwrite/tests/data/demo-basic.hwpx

.PHONY: verify verify-full hygiene nostd wasm corpus test oracle wasm-bench fuzz-full

verify: hygiene nostd wasm corpus test

hygiene:
	@grep -qx '#!\[no_std\]' src/lib.rs || { echo 'tplfill: src/lib.rs is not #![no_std]'; exit 1; }
	@grep -qx '#!\[forbid(unsafe_code)\]' src/lib.rs || { echo 'tplfill: missing #![forbid(unsafe_code)]'; exit 1; }
	@if grep -rnwE 'unsafe' src --include=*.rs | grep -v 'forbid(unsafe_code)'; then echo 'tplfill: unsafe in src/'; exit 1; fi
	@echo 'tplfill: no_std, forbid(unsafe_code), no unsafe blocks'

nostd:
	$(CARGO) build -q -p tplfill --lib --no-default-features

wasm:
	$(CARGO) build -q -p tplfill --lib --no-default-features --target wasm32-unknown-unknown
	@echo 'tplfill: wasm32-unknown-unknown no_std build ok'

corpus:
	@if command -v $(PY) >/dev/null; then \
	  mkdir -p $(T) && rm -rf $(T)/corpus && mkdir $(T)/corpus && \
	  $(PY) -I $(R)/mkcorpus.py $(T)/corpus $(HWPX_BASE) >/dev/null && \
	  for f in $(T)/corpus/*; do cmp -s $$f tests/data/$$(basename $$f) || { echo "tplfill: tests/data/$$(basename $$f) differs from mkcorpus.py"; exit 1; }; done && \
	  echo "tplfill: mkcorpus.py rebuilds the $$(ls $(T)/corpus | wc -l) hand-written templates byte for byte"; \
	else echo 'tplfill: python3 not found, corpus rebuild skipped'; fi

test:
	@mkdir -p $(T)
	$(CARGO) test -q --release -p tplfill -- --nocapture > $(T)/test.log 2>&1 || { tail -60 $(T)/test.log; exit 1; }
	@grep -oE '(corpus|combine): [0-9]+ templates.*|naive: per-run.*|(cases|fuzz|cli): .*' $(T)/test.log | sed 's/^/tplfill: /'
	@grep -E '^test result' $(T)/test.log | awk '{p+=$$4; f+=$$6} END {print "tplfill: " p " tests passed, " f " failed"}'

verify-full: verify oracle wasm-bench fuzz-full

oracle:
	@for t in soffice pdftotext pdfimages; do command -v $$t >/dev/null || { echo "tplfill: $$t not found (LibreOffice, poppler-utils)"; exit 1; }; done
	@$(PY) -c 'import pypdf' 2>/dev/null || { echo 'tplfill: python3 pypdf not found'; exit 1; }
	$(CARGO) build -q --release -p tplfill
	@mkdir -p $(T) && rm -rf $(T)/oracle
	$(PY) -I $(R)/oracle.py $(BIN) tests/data $(T)/oracle 300 | sed 's/^/tplfill: /'; test $${PIPESTATUS[0]} -eq 0

wasm-bench:
	cd $(R)/wasmbench && CARGO_TARGET_DIR=$(abspath $(ROOT))/target/wasmbench $(CARGO) build -q --release --target wasm32-unknown-unknown
	node $(R)/wasmbench/bench.mjs $(ROOT)/target/wasmbench/wasm32-unknown-unknown/release/tplfill_wasmbench.wasm 300 tests/data/*.docx tests/data/*.hwpx | sed 's/^/tplfill: /'; test $${PIPESTATUS[0]} -eq 0

fuzz-full:
	TPLFILL_FUZZ=200000 TPLFILL_SEED=$$RANDOM$$RANDOM $(CARGO) test -q --release -p tplfill --test fuzz mutated -- --nocapture 2>&1 | grep -E '^fuzz: |panicked|saved to' | sed 's/^/tplfill: /'; test $${PIPESTATUS[0]} -eq 0
