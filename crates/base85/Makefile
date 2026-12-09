# base85 gate. Run from the repository root as `make verify.base85`, or here as
# `make verify`.
#
# verify (quick, no network; a few seconds):
#   hygiene   no_std + alloc, forbid(unsafe_code), no `unsafe` in src/
#   wasm      the library builds for wasm32-unknown-unknown without std
#   test      cargo test --release:
#             - oracle: a differential against CPython base64.a85* (defaults) and
#               base64.b85* (RFC 1924), over structured + random encode inputs
#               and ~3000 decode strings incl. malformed ones (research/round45).
#             - robustness: 200k byte strings round-trip through both codecs;
#               400k random ASCII strings decode without panic.
#             - documented: z shortcut, strict overlong, whitespace (no \f),
#               lone-char rule, b85 alphabet.
#
# verify-full also runs oracle-drift (scripts/oracle-drift.sh base85): the pinned
# oracle re-derives the committed corpus in a scratch directory and any byte
# difference fails (exit 1); an oracle that cannot run here fails as
# UNVERIFIED (exit 2). Pins: scripts/oracle-pins.env and the lockfiles under
# research/; table in research/ORACLES.md.

SHELL := /bin/bash
CARGO ?= cargo
ROOT := ../..
RES := $(ROOT)/research/round45/base85

.PHONY: verify verify-full hygiene wasm test oracle-drift

verify: hygiene wasm test

hygiene:
	@grep -qx '#!\[no_std\]' src/lib.rs || { echo 'base85: src/lib.rs is not #![no_std]'; exit 1; }
	@grep -qx '#!\[forbid(unsafe_code)\]' src/lib.rs || { echo 'base85: missing #![forbid(unsafe_code)]'; exit 1; }
	@! grep -rnw unsafe src --include=*.rs || { echo 'base85: unsafe in src/'; exit 1; }
	@echo 'base85: no_std, forbid(unsafe_code), no unsafe blocks'

wasm:
	$(CARGO) build -q -p base85 --lib --no-default-features --target wasm32-unknown-unknown
	@echo 'base85: wasm32-unknown-unknown no_std build ok'

LOG := $(ROOT)/target/base85-test.log
test:
	@mkdir -p $(ROOT)/target
	$(CARGO) test -q --release -p base85 -- --nocapture > $(LOG) 2>&1 || { tail -60 $(LOG); exit 1; }
	@grep -oE '(oracle|robustness|documented):.*' $(LOG)

verify-full: verify oracle-drift

oracle-drift:
	@$(ROOT)/scripts/oracle-drift.sh base85
