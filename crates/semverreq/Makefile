# semverreq gate. Run from the repository root as `make verify.semverreq`,
# or here as `make verify`.
#
# verify (quick, no network; a few seconds):
#   hygiene   no_std + alloc, forbid(unsafe_code), no `unsafe` in src/
#   wasm      the library builds for wasm32-unknown-unknown without std
#   test      cargo test --release:
#             - oracle: valid_range + satisfies == node-semver on 9274 cases
#               (1509 satisfied) across npm's full range grammar (research/round27)
#             - desugar: Range/Version Display, Version Ord and maxSatisfying ==
#               node-semver (tests/data/desugar.tsv, research/round27/ver/desugar.js)
#             - robustness: 200k random (version, range) pairs never panic and
#               are deterministic; an invalid range is never satisfied
#
# verify-full also runs oracle-drift (scripts/oracle-drift.sh semverreq): the pinned
# oracle re-derives the committed corpus in a scratch directory and any byte
# difference fails (exit 1); an oracle that cannot run here fails as
# UNVERIFIED (exit 2). Pins: scripts/oracle-pins.env and the lockfiles under
# research/; table in research/ORACLES.md.

SHELL := /bin/bash
CARGO ?= cargo
ROOT := ../..
RES := $(ROOT)/research/round27/ver

.PHONY: verify verify-full hygiene wasm test oracle-drift

verify: hygiene wasm test

hygiene:
	@grep -qx '#!\[no_std\]' src/lib.rs || { echo 'semverreq: src/lib.rs is not #![no_std]'; exit 1; }
	@grep -qx '#!\[forbid(unsafe_code)\]' src/lib.rs || { echo 'semverreq: missing #![forbid(unsafe_code)]'; exit 1; }
	@! grep -rnw unsafe src --include=*.rs || { echo 'semverreq: unsafe in src/'; exit 1; }
	@echo 'semverreq: no_std, forbid(unsafe_code), no unsafe blocks'

wasm:
	$(CARGO) build -q -p semverreq --lib --no-default-features --target wasm32-unknown-unknown
	@echo 'semverreq: wasm32-unknown-unknown no_std build ok'

LOG := $(ROOT)/target/semverreq-test.log
test:
	@mkdir -p $(ROOT)/target
	$(CARGO) test -q --release -p semverreq -- --nocapture > $(LOG) 2>&1 || { tail -60 $(LOG); exit 1; }
	@grep -oE '(oracle|robustness|documented):.*' $(LOG)

verify-full: verify oracle-drift

oracle-drift:
	@$(ROOT)/scripts/oracle-drift.sh semverreq
