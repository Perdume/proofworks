# uucode gate. Run from the repository root as `make verify.uucode`, or here as
# `make verify`.
#
# verify (quick, no network; a few seconds):
#   hygiene   no_std + alloc, forbid(unsafe_code), no `unsafe` in src/
#   wasm      the library builds for wasm32-unknown-unknown without std
#   test      cargo test --release:
#             - oracle: a differential against CPython binascii.b2a_uu /
#               a2b_uu over structured + random inputs, both backtick modes,
#               including the error paths (research/round48).
#             - robustness: 300k byte strings round-trip a2b_uu(b2a_uu(x))==x
#               (both modes); whole-file uuencode/uudecode round-trips;
#               500k random lines decode without panic.
#             - documented: length byte, backtick, padding, begin/end framing.
#
# verify-full also runs oracle-drift (scripts/oracle-drift.sh uucode): the pinned
# oracle re-derives the committed corpus in a scratch directory and any byte
# difference fails (exit 1); an oracle that cannot run here fails as
# UNVERIFIED (exit 2). Pins: scripts/oracle-pins.env and the lockfiles under
# research/; table in research/ORACLES.md.

SHELL := /bin/bash
CARGO ?= cargo
ROOT := ../..
RES := $(ROOT)/research/round48/uucode

.PHONY: verify verify-full hygiene wasm test oracle-drift

verify: hygiene wasm test

hygiene:
	@grep -qx '#!\[no_std\]' src/lib.rs || { echo 'uucode: src/lib.rs is not #![no_std]'; exit 1; }
	@grep -qx '#!\[forbid(unsafe_code)\]' src/lib.rs || { echo 'uucode: missing #![forbid(unsafe_code)]'; exit 1; }
	@! grep -rnw unsafe src --include=*.rs || { echo 'uucode: unsafe in src/'; exit 1; }
	@echo 'uucode: no_std, forbid(unsafe_code), no unsafe blocks'

wasm:
	$(CARGO) build -q -p uucode --lib --no-default-features --target wasm32-unknown-unknown
	@echo 'uucode: wasm32-unknown-unknown no_std build ok'

LOG := $(ROOT)/target/uucode-test.log
test:
	@mkdir -p $(ROOT)/target
	$(CARGO) test -q --release -p uucode -- --nocapture > $(LOG) 2>&1 || { tail -60 $(LOG); exit 1; }
	@grep -oE '(oracle|robustness|documented):.*' $(LOG)

verify-full: verify oracle-drift

oracle-drift:
	@$(ROOT)/scripts/oracle-drift.sh uucode
