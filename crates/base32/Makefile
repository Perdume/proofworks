# base32 gate. Run from the repository root as `make verify.base32`, or here as
# `make verify`.
#
# verify (quick, no network; a few seconds):
#   hygiene   no_std + alloc, forbid(unsafe_code), no `unsafe` in src/
#   wasm      the library builds for wasm32-unknown-unknown without std
#   test      cargo test --release:
#             - oracle (encode): CPython base64 b32/b32hex, Go agrees
#               (research/round37); RFC 4648 section 10 vectors.
#             - oracle (decode): CPython base32/base32hex decode differential;
#               this crate accepts exactly the canonical set and rejects every
#               non-canonical (malleable) alias CPython/Go accept.
#             - oracle (exhaustive): partial-block bijection + trailing-bit
#               rejection over all 32 final symbols.
#             - robustness: 2M random texts never panic and every accepted
#               string is canonical; 1M random byte strings round-trip.
#             - documented: canonical form, padding and alphabet rules.
#
# verify-full also runs oracle-drift (scripts/oracle-drift.sh base32): the pinned
# oracle re-derives the committed corpus in a scratch directory and any byte
# difference fails (exit 1); an oracle that cannot run here fails as
# UNVERIFIED (exit 2). Pins: scripts/oracle-pins.env and the lockfiles under
# research/; table in research/ORACLES.md.

SHELL := /bin/bash
CARGO ?= cargo
ROOT := ../..
RES := $(ROOT)/research/round37/base32

.PHONY: verify verify-full hygiene wasm test oracle-drift

verify: hygiene wasm test

hygiene:
	@grep -qx '#!\[no_std\]' src/lib.rs || { echo 'base32: src/lib.rs is not #![no_std]'; exit 1; }
	@grep -qx '#!\[forbid(unsafe_code)\]' src/lib.rs || { echo 'base32: missing #![forbid(unsafe_code)]'; exit 1; }
	@! grep -rnw unsafe src --include=*.rs || { echo 'base32: unsafe in src/'; exit 1; }
	@echo 'base32: no_std, forbid(unsafe_code), no unsafe blocks'

wasm:
	$(CARGO) build -q -p base32 --lib --no-default-features --target wasm32-unknown-unknown
	@echo 'base32: wasm32-unknown-unknown no_std build ok'

LOG := $(ROOT)/target/base32-test.log
test:
	@mkdir -p $(ROOT)/target
	$(CARGO) test -q --release -p base32 -- --nocapture > $(LOG) 2>&1 || { tail -60 $(LOG); exit 1; }
	@grep -oE '(oracle|robustness|documented):.*' $(LOG)

verify-full: verify oracle-drift

oracle-drift:
	@$(ROOT)/scripts/oracle-drift.sh base32
