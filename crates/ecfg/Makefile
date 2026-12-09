# ecfg gate. Run from the repository root as `make verify.ecfg`, or here as `make verify`.
#
# verify (quick, no network; a few seconds):
#   hygiene   no_std + alloc, forbid(unsafe_code), no `unsafe` in src/
#   wasm      the library builds for wasm32-unknown-unknown without std
#   test      cargo test --release:
#             - oracle: ecfg::resolve == the official EditorConfig Python core
#               v0.17.1 on 1099 cases: 61 crafted (every glob/property/root
#               feature), the official editorconfig-core-test glob+properties
#               fixtures, and 900 randomly fuzzed configs (research/round24)
#             - robustness: 300k random patterns + 40k random configs never
#               panic; matching and resolution are deterministic
#
# verify-full also runs oracle-drift (scripts/oracle-drift.sh ecfg): the pinned
# oracle re-derives the committed corpus in a scratch directory and any byte
# difference fails (exit 1); an oracle that cannot run here fails as
# UNVERIFIED (exit 2). Pins: scripts/oracle-pins.env and the lockfiles under
# research/; table in research/ORACLES.md.

SHELL := /bin/bash
CARGO ?= cargo
ROOT := ../..
RES := $(ROOT)/research/round24/ec

.PHONY: verify verify-full hygiene wasm test oracle-drift

verify: hygiene wasm test

hygiene:
	@grep -qx '#!\[no_std\]' src/lib.rs || { echo 'ecfg: src/lib.rs is not #![no_std]'; exit 1; }
	@grep -qx '#!\[forbid(unsafe_code)\]' src/lib.rs || { echo 'ecfg: missing #![forbid(unsafe_code)]'; exit 1; }
	@! grep -rnw unsafe src --include=*.rs || { echo 'ecfg: unsafe in src/'; exit 1; }
	@echo 'ecfg: no_std, forbid(unsafe_code), no unsafe blocks'

wasm:
	$(CARGO) build -q -p ecfg --lib --no-default-features --target wasm32-unknown-unknown
	@echo 'ecfg: wasm32-unknown-unknown no_std build ok'

LOG := $(ROOT)/target/ecfg-test.log
test:
	@mkdir -p $(ROOT)/target
	$(CARGO) test -q --release -p ecfg -- --nocapture > $(LOG) 2>&1 || { tail -60 $(LOG); exit 1; }
	@grep -oE '(oracle|robustness):.*' $(LOG)

verify-full: verify oracle-drift

oracle-drift:
	@$(ROOT)/scripts/oracle-drift.sh ecfg
