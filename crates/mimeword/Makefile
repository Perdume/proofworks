# mimeword gate. Run from the repository root as `make verify.mimeword`, or here
# as `make verify`.
#
# verify (quick, no network; a few seconds):
#   hygiene   no_std + alloc, forbid(unsafe_code), no `unsafe` in src/
#   wasm      the library builds for wasm32-unknown-unknown without std
#   test      cargo test --release:
#             - oracle: a differential against CPython email.header.decode_header
#               (RFC 2047) over structured + ~6000 randomized headers, incl.
#               malformed words, adjacent-word merging, and whitespace rules
#               (research/round47).
#             - robustness: 200k well-formed B/Q words round-trip; 500k random
#               =?-laden strings decode without panic.
#             - documented: B lenient base64, Q underscore->space, merge rules.
#
# verify-full also runs oracle-drift (scripts/oracle-drift.sh mimeword): the pinned
# oracle re-derives the committed corpus in a scratch directory and any byte
# difference fails (exit 1); an oracle that cannot run here fails as
# UNVERIFIED (exit 2). Pins: scripts/oracle-pins.env and the lockfiles under
# research/; table in research/ORACLES.md.

SHELL := /bin/bash
CARGO ?= cargo
ROOT := ../..
RES := $(ROOT)/research/round47/mimeword

.PHONY: verify verify-full hygiene wasm test oracle-drift

verify: hygiene wasm test

hygiene:
	@grep -qx '#!\[no_std\]' src/lib.rs || { echo 'mimeword: src/lib.rs is not #![no_std]'; exit 1; }
	@grep -qx '#!\[forbid(unsafe_code)\]' src/lib.rs || { echo 'mimeword: missing #![forbid(unsafe_code)]'; exit 1; }
	@! grep -rnw unsafe src --include=*.rs || { echo 'mimeword: unsafe in src/'; exit 1; }
	@echo 'mimeword: no_std, forbid(unsafe_code), no unsafe blocks'

wasm:
	$(CARGO) build -q -p mimeword --lib --no-default-features --target wasm32-unknown-unknown
	@echo 'mimeword: wasm32-unknown-unknown no_std build ok'

LOG := $(ROOT)/target/mimeword-test.log
test:
	@mkdir -p $(ROOT)/target
	$(CARGO) test -q --release -p mimeword -- --nocapture > $(LOG) 2>&1 || { tail -60 $(LOG); exit 1; }
	@grep -oE '(oracle|robustness|documented):.*' $(LOG)

verify-full: verify oracle-drift

oracle-drift:
	@$(ROOT)/scripts/oracle-drift.sh mimeword
