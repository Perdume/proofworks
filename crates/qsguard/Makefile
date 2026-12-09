# qsguard gate. Run from the repository root as `make verify.qsguard`,
# or here as `make verify`.
#
# verify (quick, no network; a few seconds):
#   hygiene   no_std + alloc, forbid(unsafe_code), no `unsafe` in src/
#             (zero external dependencies is checked by the root Makefile)
#   wasm      the library builds for wasm32-unknown-unknown without std
#   test      cargo test --release:
#             - corpus oracle: the go()/python()/node() presets reproduce the
#               parameter sets recorded by the real Go/Python/Node parsers in
#               research/round16 for all 16 cases, including Go's partial
#               semicolon-reject behaviour
#             - detector: hazards() agrees with diverges() (running all three
#               presets) on every case; exactly 6 HPP-divergent cases flagged
#             - percent/plus decoding, empty-key handling, hazard classes
#
# verify-full also runs oracle-drift (scripts/oracle-drift.sh qsguard): the pinned
# oracle re-derives the committed corpus in a scratch directory and any byte
# difference fails (exit 1); an oracle that cannot run here fails as
# UNVERIFIED (exit 2). Pins: scripts/oracle-pins.env and the lockfiles under
# research/; table in research/ORACLES.md.

SHELL := /bin/bash
CARGO ?= cargo
ROOT := ../..
RES := $(ROOT)/research/round16/querystring

.PHONY: verify verify-full hygiene wasm test oracle-drift

verify: hygiene wasm test

hygiene:
	@grep -qx '#!\[no_std\]' src/lib.rs || { echo 'qsguard: src/lib.rs is not #![no_std]'; exit 1; }
	@grep -qx '#!\[forbid(unsafe_code)\]' src/lib.rs || { echo 'qsguard: missing #![forbid(unsafe_code)]'; exit 1; }
	@! grep -rnw unsafe src --include=*.rs || { echo 'qsguard: unsafe in src/'; exit 1; }
	@echo 'qsguard: no_std, forbid(unsafe_code), no unsafe blocks'

wasm:
	$(CARGO) build -q -p qsguard --lib --no-default-features --target wasm32-unknown-unknown
	@echo 'qsguard: wasm32-unknown-unknown no_std build ok'

LOG := $(ROOT)/target/qsguard-test.log
test:
	@mkdir -p $(ROOT)/target
	$(CARGO) test -q --release -p qsguard -- --nocapture > $(LOG) 2>&1 || { tail -40 $(LOG); exit 1; }
	@grep -oE '(oracle|presets|detector|hazard classes|robustness):.*' $(LOG)

verify-full: verify oracle-drift

# Re-run the reference parsers and confirm the recorded snapshots are current.
oracle-drift:
	@$(ROOT)/scripts/oracle-drift.sh qsguard
