# uritemplate gate. Run from the repository root as `make verify.uritemplate`,
# or here as `make verify`.
#
# verify (quick, no network; a few seconds):
#   hygiene   no_std + alloc, forbid(unsafe_code), no `unsafe` in src/
#   wasm      the library builds for wasm32-unknown-unknown without std
#   test      cargo test --release:
#             - oracle: the official uritemplate-test suite (270 cases: 234
#               positive incl. "acceptable answers" sets, 36 negative that must
#               be rejected) across all 4 RFC 6570 levels (research/round31)
#             - robustness: 400k random templates never panic, are
#               deterministic, and successful expansions are ASCII
#
# verify-full also runs oracle-drift (scripts/oracle-drift.sh uritemplate): the pinned
# oracle re-derives the committed corpus in a scratch directory and any byte
# difference fails (exit 1); an oracle that cannot run here fails as
# UNVERIFIED (exit 2). Pins: scripts/oracle-pins.env and the lockfiles under
# research/; table in research/ORACLES.md.

SHELL := /bin/bash
CARGO ?= cargo
ROOT := ../..
RES := $(ROOT)/research/round31/uritemplate

.PHONY: verify verify-full hygiene wasm test oracle-drift

verify: hygiene wasm test

hygiene:
	@grep -qx '#!\[no_std\]' src/lib.rs || { echo 'uritemplate: src/lib.rs is not #![no_std]'; exit 1; }
	@grep -qx '#!\[forbid(unsafe_code)\]' src/lib.rs || { echo 'uritemplate: missing #![forbid(unsafe_code)]'; exit 1; }
	@! grep -rnw unsafe src --include=*.rs || { echo 'uritemplate: unsafe in src/'; exit 1; }
	@echo 'uritemplate: no_std, forbid(unsafe_code), no unsafe blocks'

wasm:
	$(CARGO) build -q -p uritemplate --lib --no-default-features --target wasm32-unknown-unknown
	@echo 'uritemplate: wasm32-unknown-unknown no_std build ok'

LOG := $(ROOT)/target/uritemplate-test.log
test:
	@mkdir -p $(ROOT)/target
	$(CARGO) test -q --release -p uritemplate -- --nocapture > $(LOG) 2>&1 || { tail -60 $(LOG); exit 1; }
	@grep -oE '(oracle|robustness|documented):.*' $(LOG)

verify-full: verify oracle-drift

oracle-drift:
	@$(ROOT)/scripts/oracle-drift.sh uritemplate
