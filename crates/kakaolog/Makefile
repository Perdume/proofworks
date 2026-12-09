# kakaolog gate. Run from the repository root as `make verify.kakaolog`, or
# here as `make verify`.
#
# verify (quick, no network; about 25 s on 4 vCPU from a cold build):
#   hygiene   no_std + alloc, forbid(unsafe_code), no `unsafe` in src/
#             (zero external dependencies is checked by the root Makefile)
#   wasm      the library builds for wasm32-unknown-unknown without std
#   test      cargo test --release:
#             - fixtures: 11 synthetic exports (8 formats, pasted chats, UTF-16)
#               give exactly the reviewed tables in tests/data/*.expected.tsv
#             - roundtrip: about 300,000 generated messages written in every
#               format and read back identically; CRLF, BOM, UTF-16 copies too
#             - paste: 20,000-message chats with 1% pasted chats (quote, block,
#               same-minute) in every .txt format; recall of the doubt marks and
#               false marks held to tests/data/paste-limits.tsv
#             - robustness: 60,000 random and mutated inputs without a panic,
#               output invariants and valid JSON
#             - linear time on adversarial lines (20 MB vs 2 MB per-MB time)
#             - throughput: a 100 MB PC and Android export
#             - cli: table, JSON, summary, forced format, synth, exit codes
#
# verify-full (needs python3): the independent Python reader
# (research/kakaolog/oracle.py, `re` + `csv`) agrees with the Rust reader on
# the fixtures and on synthetic exports with pasted chats in every format; a
# million fuzz inputs and 300 round-trip seeds per format.

SHELL := /bin/bash
CARGO ?= cargo
ROOT := ../..
R := $(ROOT)/research/kakaolog
BIN := $(ROOT)/target/release/kakaolog
LOG := $(ROOT)/target/kakaolog-test.log

.PHONY: verify verify-full hygiene wasm test oracle deep

verify: hygiene wasm test

hygiene:
	@grep -qx '#!\[no_std\]' src/lib.rs || { echo 'kakaolog: src/lib.rs is not #![no_std]'; exit 1; }
	@grep -qx '#!\[forbid(unsafe_code)\]' src/lib.rs || { echo 'kakaolog: missing #![forbid(unsafe_code)]'; exit 1; }
	@! grep -rnw unsafe src --include=*.rs || { echo 'kakaolog: unsafe in src/'; exit 1; }
	@echo 'kakaolog: no_std, forbid(unsafe_code), no unsafe blocks'

wasm:
	$(CARGO) build -q -p kakaolog --lib --no-default-features --target wasm32-unknown-unknown
	@echo 'kakaolog: wasm32-unknown-unknown no_std build ok'

test:
	@mkdir -p $(ROOT)/target
	$(CARGO) test -q --release -p kakaolog -- --nocapture --test-threads 4 > $(LOG) 2>&1 || { tail -60 $(LOG); exit 1; }
	@grep -oE '((fixtures|roundtrip|robustness|linear time|throughput|cli):|paste: (all txt formats|csv)).*' $(LOG)

verify-full: verify oracle deep

oracle:
	$(CARGO) build -q --release -p kakaolog
	@command -v python3 >/dev/null || { echo 'kakaolog: python3 missing, oracle skipped'; exit 0; }; \
	$(R)/compare.sh $(BIN) 12

deep:
	KAKAOLOG_FUZZ=1000000 KAKAOLOG_SEEDS=300 $(CARGO) test -q --release -p kakaolog --test robustness --test roundtrip -- --nocapture 2>&1 | grep -E 'robustness:|roundtrip:|panicked'
