# csvguard gate. Run from the repository root as `make verify.csvguard`, or here as
# `make verify`.
#
# verify (quick, no network, no oracles; about 40 s on 4 vCPU from a cold build):
#   hygiene      no_std + alloc, forbid(unsafe_code), no `unsafe` in src/
#                (zero external dependencies is checked by the root Makefile)
#   wasm         the library builds for wasm32-unknown-unknown without std
#   test         cargo test --release:
#                - corpus: the eight reader models reproduce the recorded behaviour of
#                  the real readers on 320,062 generated documents (digest per 1,024)
#                - verbatim: every input of up to 8 bytes over a , " CR LF 0xFF parses
#                  and prints back to itself; written tables read back exactly
#                - rfc4180: the clear cases of RFC 4180 section 2
#                - portable: every document of up to 6 characters over 12 symbols, and
#                  every corpus document, that passes check() is read as its RFC 4180
#                  table by all eight models (default and strict profiles); each rule's
#                  examples are misread by exactly the readers the rule names
#                - format: random tables formatted, read back by all eight models,
#                  canonical; refusals are justified
#                - conformance: the models return what the real readers returned on
#                  conformance/cases.jsonl
#                - cli, robustness (no panic), linear time (rows of quoted fields; and
#                  three shapes of one line, where twice the input must cost under three
#                  times the time: parse, check, the eight models, lint)
#                - pandas model: a loop replayed from its record reads as the loop walked
#                  byte by byte (3,000 random documents); the allowance for reading lines
#                  again is counted by the row and ends in the error kind `runaway`
#                - lint_summary equals lint (random inputs, every 16th corpus document)
#                  and peaks at under a quarter of lint's memory, under 64 B per input
#                  byte, on 4 MiB of one-byte fields (counting allocator)
#
# verify-full (needs go, node v22 + npm, python 3 + pandas 3.0, ruby, php, cargo, and
# network for the first oracle build):
#   oracles      build the pinned real readers (research/csvguard/oracles)
#   record       re-run the eight real readers on the 320,062 corpus documents and
#                require the digests in tests/data/oracle-record.tsv (oracle drift)
#   conformance  the real readers still return what conformance/cases.jsonl records
#   portable     the real readers (not the models) read every portable document of up
#                to 6 characters over 12 symbols and 15,000 formatter outputs as their
#                RFC 4180 tables (default and strict profiles), and misread each rule's
#                examples exactly as the rule says
#   deep         the exhaustive tests one symbol deeper (7 characters, 9 bytes)

SHELL := /bin/bash
CARGO ?= cargo
PY ?= python3
ROOT := ../..
R := $(ROOT)/research/csvguard
GATE := /tmp/csvguard-gate

.PHONY: verify verify-full hygiene wasm test oracles record conformance portable deep

verify: hygiene wasm test

hygiene:
	@grep -qx '#!\[no_std\]' src/lib.rs || { echo 'csvguard: src/lib.rs is not #![no_std]'; exit 1; }
	@grep -qx '#!\[forbid(unsafe_code)\]' src/lib.rs || { echo 'csvguard: missing #![forbid(unsafe_code)]'; exit 1; }
	@! grep -rnw unsafe src --include=*.rs || { echo 'csvguard: unsafe in src/'; exit 1; }
	@echo 'csvguard: no_std, forbid(unsafe_code), no unsafe blocks'

wasm:
	$(CARGO) build -q -p csvguard --lib --no-default-features --target wasm32-unknown-unknown
	@echo 'csvguard: wasm32-unknown-unknown no_std build ok'

LOG := $(ROOT)/target/csvguard-test.log
SUMMARY := (oracle record|verbatim|writer|rfc4180|exhaustive|oracle corpus|rules|field limit|format|conformance|robustness|linear time|lint summary|memory|pandas laps)
test:
	@mkdir -p $(ROOT)/target
	$(CARGO) test -q --release -p csvguard -- --nocapture --test-threads 4 > $(LOG) 2>&1 || { tail -60 $(LOG); exit 1; }
	@grep -oE '^\.*$(SUMMARY).*' $(LOG) | sed 's/^\.*//'

verify-full: verify oracles record conformance portable deep

oracles:
	$(R)/oracles/build.sh

record:
	@rm -rf $(GATE) && mkdir -p $(GATE)
	$(CARGO) run -q --release -p csvguard --example corpus -- $(GATE)/corpus
	$(PY) $(R)/record.py --corpus $(GATE)/corpus --check tests/data/oracle-record.tsv

conformance:
	$(CARGO) build -q --release -p csvguard
	$(PY) $(R)/conformance.py --check

portable:
	@mkdir -p $(GATE)
	$(CARGO) run -q --release -p csvguard --example portable_docs -- $(GATE)/portable.jsonl
	$(PY) $(R)/portable.py $(GATE)/portable.jsonl

deep:
	@mkdir -p $(GATE)
	CSVGUARD_DEPTH=7 $(CARGO) test -q --release -p csvguard --test portable --test roundtrip -- --nocapture > $(GATE)/deep.log 2>&1 || { tail -60 $(GATE)/deep.log; exit 1; }
	@grep -oE '^\.*$(SUMMARY).*' $(GATE)/deep.log | sed 's/^\.*//'
