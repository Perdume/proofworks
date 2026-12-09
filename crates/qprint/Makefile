# qprint gate. Run from the repository root as `make verify.qprint`, or here as
# `make verify`.
#
# verify (quick, no network; a few seconds):
#   hygiene   no_std + alloc, forbid(unsafe_code), no `unsafe` in src/
#   wasm      the library builds for wasm32-unknown-unknown without std
#   test      cargo test --release:
#             - oracle: a differential against CPython binascii.b2a_qp / a2b_qp
#               (RFC 2045 §6.7) over structured + random inputs, all four encode
#               flag combos and both decode header modes (research/round46).
#             - robustness: 300k byte strings round-trip decode(encode(x))==x;
#               500k random QP-ish strings decode without panic.
#             - documented: trailing-ws, dot line, CRLF, binary/header modes.
#
# verify-full also runs oracle-drift (scripts/oracle-drift.sh qprint): the pinned
# oracle re-derives the committed corpus in a scratch directory and any byte
# difference fails (exit 1); an oracle that cannot run here fails as
# UNVERIFIED (exit 2). Pins: scripts/oracle-pins.env and the lockfiles under
# research/; table in research/ORACLES.md.

SHELL := /bin/bash
CARGO ?= cargo
ROOT := ../..
RES := $(ROOT)/research/round46/qprint

.PHONY: verify verify-full hygiene wasm test oracle-drift

verify: hygiene wasm test

hygiene:
	@grep -qx '#!\[no_std\]' src/lib.rs || { echo 'qprint: src/lib.rs is not #![no_std]'; exit 1; }
	@grep -qx '#!\[forbid(unsafe_code)\]' src/lib.rs || { echo 'qprint: missing #![forbid(unsafe_code)]'; exit 1; }
	@! grep -rnw unsafe src --include=*.rs || { echo 'qprint: unsafe in src/'; exit 1; }
	@echo 'qprint: no_std, forbid(unsafe_code), no unsafe blocks'

wasm:
	$(CARGO) build -q -p qprint --lib --no-default-features --target wasm32-unknown-unknown
	@echo 'qprint: wasm32-unknown-unknown no_std build ok'

LOG := $(ROOT)/target/qprint-test.log
test:
	@mkdir -p $(ROOT)/target
	$(CARGO) test -q --release -p qprint -- --nocapture > $(LOG) 2>&1 || { tail -60 $(LOG); exit 1; }
	@grep -oE '(oracle|robustness|documented):.*' $(LOG)

verify-full: verify oracle-drift

oracle-drift:
	@$(ROOT)/scripts/oracle-drift.sh qprint
