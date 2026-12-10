# jcs gate. Run from the repository root as `make verify.jcs`, or here as
# `make verify`.
#
# verify (quick, no network; a few seconds):
#   hygiene   no_std + alloc, forbid(unsafe_code), no `unsafe` in src/
#   wasm      the library builds for wasm32-unknown-unknown without std
#   test      cargo test --release:
#             - oracle (file vectors): the official cyberphone/json-
#               canonicalization testdata (RFC 8785) input->output pairs, byte
#               exact (research/round36).
#             - oracle (numbers): 30k ECMAScript number-formatting cases
#               differential against node JSON.stringify.
#             - robustness: 500k random texts never panic the parser and
#               canonicalization is idempotent; 1M random doubles format without
#               panic and finite values round-trip exactly; 128 levels of
#               nesting are read and one more is TooDeep, five million
#               brackets answered on a 256 KiB stack; an object of 400,001
#               members with every key repeated keeps first place and last
#               value when parsed, in linear time, and a document that
#               repeats a name has no canonical form (DuplicateName).
#             - documented: whitespace removal, UTF-16 key order, escaping.
#
# verify-full also runs oracle-drift (scripts/oracle-drift.sh jcs): the pinned
# oracle re-derives the committed corpus in a scratch directory and any byte
# difference fails (exit 1); an oracle that cannot run here fails as
# UNVERIFIED (exit 2). Pins: scripts/oracle-pins.env and the lockfiles under
# research/; table in research/ORACLES.md.

SHELL := /bin/bash
CARGO ?= cargo
ROOT := ../..
RES := $(ROOT)/research/round36/jcs

.PHONY: verify verify-full hygiene wasm test oracle-drift

verify: hygiene wasm test

hygiene:
	@grep -qx '#!\[no_std\]' src/lib.rs || { echo 'jcs: src/lib.rs is not #![no_std]'; exit 1; }
	@grep -qx '#!\[forbid(unsafe_code)\]' src/lib.rs || { echo 'jcs: missing #![forbid(unsafe_code)]'; exit 1; }
	@! grep -rnw unsafe src --include=*.rs || { echo 'jcs: unsafe in src/'; exit 1; }
	@echo 'jcs: no_std, forbid(unsafe_code), no unsafe blocks'

wasm:
	$(CARGO) build -q -p jcs --lib --no-default-features --target wasm32-unknown-unknown
	@echo 'jcs: wasm32-unknown-unknown no_std build ok'

LOG := $(ROOT)/target/jcs-test.log
test:
	@mkdir -p $(ROOT)/target
	$(CARGO) test -q --release -p jcs -- --nocapture > $(LOG) 2>&1 || { tail -60 $(LOG); exit 1; }
	@grep -oE '(oracle|robustness|documented):.*' $(LOG)

verify-full: verify oracle-drift

oracle-drift:
	@$(ROOT)/scripts/oracle-drift.sh jcs
