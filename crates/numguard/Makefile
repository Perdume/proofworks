# numguard gate. Run from the repository root as `make verify.numguard`,
# or here as `make verify`.
#
# verify (quick, no network; a few seconds):
#   hygiene   no_std + alloc, forbid(unsafe_code), no `unsafe` in src/
#   wasm      the library builds for wasm32-unknown-unknown without std
#   test      cargo test --release:
#             - strict parser: canonical i64 accept, ambiguous reject, overflow
#             - corpus oracle: hazards() flags exactly the 16 integer strings Go
#               strconv / Python int / Node parseInt / C strtol read differently
#               (research/round19), none of the convergent ones
#             - robustness: 200k random inputs never panic; strict parser agrees
#               with Rust's own i64 parser on 50k canonical integers
#
# verify-full also runs oracle-drift (scripts/oracle-drift.sh numguard): the pinned
# oracle re-derives the committed corpus in a scratch directory and any byte
# difference fails (exit 1); an oracle that cannot run here fails as
# UNVERIFIED (exit 2). Pins: scripts/oracle-pins.env and the lockfiles under
# research/; table in research/ORACLES.md.

SHELL := /bin/bash
CARGO ?= cargo
ROOT := ../..
RES := $(ROOT)/research/round19/intparse

.PHONY: verify verify-full hygiene wasm test oracle-drift

verify: hygiene wasm test

hygiene:
	@grep -qx '#!\[no_std\]' src/lib.rs || { echo 'numguard: src/lib.rs is not #![no_std]'; exit 1; }
	@grep -qx '#!\[forbid(unsafe_code)\]' src/lib.rs || { echo 'numguard: missing #![forbid(unsafe_code)]'; exit 1; }
	@! grep -rnw unsafe src --include=*.rs || { echo 'numguard: unsafe in src/'; exit 1; }
	@echo 'numguard: no_std, forbid(unsafe_code), no unsafe blocks'

wasm:
	$(CARGO) build -q -p numguard --lib --no-default-features --target wasm32-unknown-unknown
	@echo 'numguard: wasm32-unknown-unknown no_std build ok'

LOG := $(ROOT)/target/numguard-test.log
test:
	@mkdir -p $(ROOT)/target
	$(CARGO) test -q --release -p numguard -- --nocapture > $(LOG) 2>&1 || { tail -40 $(LOG); exit 1; }
	@grep -oE '(oracle|detector|robustness):.*' $(LOG)

verify-full: verify oracle-drift

oracle-drift:
	@$(ROOT)/scripts/oracle-drift.sh numguard
