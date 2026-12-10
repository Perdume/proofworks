# hwp5read gate. Run from the repository root as `make verify.hwp5read`, or here as
# `make verify`.
#
# verify (quick, no network; about 20 s on 4 vCPU from a cold build):
#   hygiene    no_std + alloc, forbid(unsafe_code), no `unsafe` in src/
#              (zero external dependencies is checked by the root Makefile)
#   wasm       the library builds for wasm32-unknown-unknown without std
#   test       cargo test --release:
#              - synthetic: documents written record by record from the format
#                description (tests/common) read back block by block: runs (underline
#                and strikeout off when the line shape is 15, as 한글 writes), alignment,
#                styles, outline numbering 1. 가. 나., bullets, numbering with start
#                and shape, paragraphs split around tables, merged cells, captions,
#                nested tables, headers/footers, footnotes/endnotes, pictures, text
#                boxes, auto numbers, ruby text, fields, skipped and unknown controls,
#                PUA kept or mapped, compressed == uncompressed, restricted documents
#                refused, CFB version 3 and 4 with mini and regular streams
#              - robustness: 20,000 mutated files and 20,000 random record streams
#                without a panic, a 32 MiB compression bomb capped, cut deflate
#                streams, 300-deep tables, linear time on 60,000 unmatched controls
#                and 200,000 paragraphs, CFB chain and directory loops
#              - cli
#
# verify-full (needs python3, network, pdftotext): the public sample (pyhwp's
# sample-5017.hwp and the XHTML pyhwp made from it, SHA-256 pinned) matches at
# >= 0.99 with old-Hangul positions left out; 24 government press releases
# published as .hwp and .pdf (research/hwp5read/corpus.tsv, SHA-256 pinned, not in
# the repository) match pdftotext at their pinned minimum (0.98, one 0.97 whose PDF
# lacks a table) and the distribution document is refused; 500,000 fuzz cases.

SHELL := /bin/bash
CARGO ?= cargo
ROOT := ../..
R := $(ROOT)/research/hwp5read
LOG := $(ROOT)/target/hwp5read-test.log
FX ?= $(ROOT)/target/hwp5read-fixtures

.PHONY: verify verify-full hygiene wasm test sample corpus deep

verify: hygiene wasm test

hygiene:
	@grep -qx '#!\[no_std\]' src/lib.rs || { echo 'hwp5read: src/lib.rs is not #![no_std]'; exit 1; }
	@grep -qx '#!\[forbid(unsafe_code)\]' src/lib.rs || { echo 'hwp5read: missing #![forbid(unsafe_code)]'; exit 1; }
	@! grep -rnw unsafe src --include=*.rs || { echo 'hwp5read: unsafe in src/'; exit 1; }
	@echo 'hwp5read: no_std, forbid(unsafe_code), no unsafe blocks'

wasm:
	$(CARGO) build -q -p hwp5read --lib --no-default-features --target wasm32-unknown-unknown
	@echo 'hwp5read: wasm32-unknown-unknown no_std build ok'

test:
	@mkdir -p $(ROOT)/target
	$(CARGO) test -q --release -p hwp5read -- --nocapture --test-threads 4 > $(LOG) 2>&1 || { tail -60 $(LOG); exit 1; }
	@grep -oE '(synthetic|plain|cfb|robustness|bomb|nesting|linear time|cli): .*' $(LOG)

verify-full: verify sample corpus deep

sample:
	$(CARGO) build -q --release -p hwp5read
	@sh $(R)/fetch_sample.sh $(FX)/sample
	@$(ROOT)/target/release/hwp5read $(FX)/sample/sample-5017.hwp > $(FX)/sample/out.txt 2>/dev/null
	@python3 -I $(R)/compare_xhtml.py $(FX)/sample/out.txt $(FX)/sample/sample-5017.xhtml 0.99

corpus:
	$(CARGO) build -q --release -p hwp5read
	@python3 -I $(R)/fetch_corpus.py $(FX)/corpus
	@python3 -I $(R)/run_corpus.py $(ROOT)/target/release/hwp5read $(FX)/corpus

deep:
	HWP5READ_FUZZ=500000 $(CARGO) test -q --release -p hwp5read --test robustness -- --nocapture 2>&1 | grep -E 'robustness:|panicked'
