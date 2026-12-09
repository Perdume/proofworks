# gongmun gate. Run from the repository root as `make verify.gongmun`, or here as
# `make verify`.
#
# verify (quick, no network; about 25 s on 4 vCPU from a cold build):
#   hygiene    no_std + alloc, forbid(unsafe_code), no `unsafe` in src/
#              (zero external dependencies is checked by the root Makefile)
#   wasm       the library builds for wasm32-unknown-unknown without std
#   test       cargo test --release:
#              - manual examples: every wrong/right pair quoted from the 2025
#                행정업무운영 편람 and the 경기도교육청 guide (tests/data/examples.tsv):
#                wrong forms are found and fixed to the manual's right form,
#                right forms raise nothing; every rule has an example
#              - documents: correct documents raise nothing, messy drafts become
#                their committed golden text (tests/data/docs)
#              - amount: shared vectors agreed with hangulkit, every 10^k boundary
#                to 10^19 and u64::MAX, 100,000 random amounts against an
#                independent oracle, and the round trip through the reader
#              - weekday: every day 1900..2100 against day counting
#              - idempotent: fix_all(fix_all(x)) == fix_all(x) with nothing
#                fixable left, on every example and 20,000 random texts
#              - robustness: 200,000 random texts without a panic, spans on
#                character boundaries; linear time on 21 adversarial patterns
#              - cli
#
# verify-full (needs python3, network, and pdftotext or pypdf): the two source
# PDFs re-downloaded and matched against their pinned SHA-256, every quoted rule
# found on its cited page (research/gongmun/sources.py); 200,000 amounts against
# the Python oracle; a million random texts; 300,000 idempotency texts.

SHELL := /bin/bash
CARGO ?= cargo
ROOT := ../..
R := $(ROOT)/research/gongmun
LOG := $(ROOT)/target/gongmun-test.log

.PHONY: verify verify-full hygiene wasm test sources oracle deep

verify: hygiene wasm test

hygiene:
	@grep -qx '#!\[no_std\]' src/lib.rs || { echo 'gongmun: src/lib.rs is not #![no_std]'; exit 1; }
	@grep -qx '#!\[forbid(unsafe_code)\]' src/lib.rs || { echo 'gongmun: missing #![forbid(unsafe_code)]'; exit 1; }
	@! grep -rnw unsafe src --include=*.rs || { echo 'gongmun: unsafe in src/'; exit 1; }
	@echo 'gongmun: no_std, forbid(unsafe_code), no unsafe blocks'

wasm:
	$(CARGO) build -q -p gongmun --lib --no-default-features --target wasm32-unknown-unknown
	@echo 'gongmun: wasm32-unknown-unknown no_std build ok'

test:
	@mkdir -p $(ROOT)/target
	$(CARGO) test -q --release -p gongmun -- --nocapture --test-threads 4 > $(LOG) 2>&1 || { tail -60 $(LOG); exit 1; }
	@grep -oE '(manual examples|coverage|documents|amount|weekday|idempotent|robustness|linear time|cli): .*' $(LOG)

verify-full: verify sources oracle deep

sources:
	@python3 -I $(R)/sources.py

oracle:
	$(CARGO) build -q --release -p gongmun
	@python3 -I $(R)/amount_oracle.py $(ROOT)/target/release/gongmun 200000

deep:
	GONGMUN_FUZZ=1000000 GONGMUN_IDEMPOTENT=300000 GONGMUN_LEN=40 $(CARGO) test -q --release -p gongmun --test robustness -- --nocapture 2>&1 | grep -E 'robustness:|idempotent:|panicked'
