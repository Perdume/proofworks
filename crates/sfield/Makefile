# sfield gate. Run from the repository root as `make verify.sfield`,
# or here as `make verify`.
#
# verify (quick, no network; a few seconds):
#   hygiene   no_std + alloc, forbid(unsafe_code), no `unsafe` in src/
#   wasm      the library builds for wasm32-unknown-unknown without std
#   test      cargo test --release:
#             - oracle: the official httpwg/structured-field-tests suite
#               (RFC 8941, 807 cases: 538 must-fail, 5 can-fail, 264 canonical
#               round-trips). Parse and serialize are checked together:
#               accepted inputs must re-serialize to the suite's canonical
#               string; rejected inputs must fail (research/round32).
#             - robustness: 400k random inputs never panic, parse is
#               deterministic, and the canonical form is idempotent.
#             - documented: RFC 8941 examples round-trip via the public API.
#
# verify-full also runs oracle-drift (scripts/oracle-drift.sh sfield): the pinned
# oracle re-derives the committed corpus in a scratch directory and any byte
# difference fails (exit 1); an oracle that cannot run here fails as
# UNVERIFIED (exit 2). Pins: scripts/oracle-pins.env and the lockfiles under
# research/; table in research/ORACLES.md.

SHELL := /bin/bash
CARGO ?= cargo
ROOT := ../..
RES := $(ROOT)/research/round32/sfield

.PHONY: verify verify-full hygiene wasm test oracle-drift

verify: hygiene wasm test

hygiene:
	@grep -qx '#!\[no_std\]' src/lib.rs || { echo 'sfield: src/lib.rs is not #![no_std]'; exit 1; }
	@grep -qx '#!\[forbid(unsafe_code)\]' src/lib.rs || { echo 'sfield: missing #![forbid(unsafe_code)]'; exit 1; }
	@! grep -rnw unsafe src --include=*.rs || { echo 'sfield: unsafe in src/'; exit 1; }
	@echo 'sfield: no_std, forbid(unsafe_code), no unsafe blocks'

wasm:
	$(CARGO) build -q -p sfield --lib --no-default-features --target wasm32-unknown-unknown
	@echo 'sfield: wasm32-unknown-unknown no_std build ok'

LOG := $(ROOT)/target/sfield-test.log
test:
	@mkdir -p $(ROOT)/target
	$(CARGO) test -q --release -p sfield -- --nocapture > $(LOG) 2>&1 || { tail -60 $(LOG); exit 1; }
	@grep -oE '(oracle|robustness|documented):.*' $(LOG)

verify-full: verify oracle-drift

oracle-drift:
	@$(ROOT)/scripts/oracle-drift.sh sfield
