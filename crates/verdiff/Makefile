# verdiff gate. Run from the repository root as `make verify.verdiff`, or here as `make verify`.
#
# verify (quick, no network; a few seconds):
#   hygiene   no_std + alloc, forbid(unsafe_code), no `unsafe` in src/
#   wasm      the library builds for wasm32-unknown-unknown without std
#   test      cargo test --release:
#             - oracle: accepts() == node-semver / Python packaging / Go
#               x/mod/semver on 1176 version strings (921 acceptance-divergent),
#               pep440::parse() == packaging str(Version), and compare() ==
#               node-semver on 112 pairs (research/round25)
#             - specifiers (research/verdiff/specifiers): SpecifierSet parse,
#               str(), prereleases, is_unsatisfiable and ranges on 4326 sets,
#               contains() on 68343 pairs and filter() on 3609 lists x 3
#               pre-release policies, PEP 440 ordering on 13600 pairs, all ==
#               packaging 26.3; intersection == every specifier on 1.6M checks
#             - pep508 (research/verdiff/pep508): Requirement parse, name,
#               extras, URL, str(specifier), str(marker) on 7977 strings and
#               Marker parse, str() and evaluate() on 5972 markers x 16
#               environments (55056 evaluations), all == packaging 26.3
#             - robustness: 300k random strings, 200k random specifier
#               sets and 200k requirement/marker strings never panic; accepts deterministic; orders antisymmetric
#             - robustness: linear time on the shapes that took the square of
#               their size (long numbers, many `!=`, value==value markers)
#             - memory: PEP 440 parse, accepts and hazards on a number of 1 MiB
#               peak at a few bytes per input byte (counting allocator)
#
# verify-full also runs oracle-drift (scripts/oracle-drift.sh verdiff): the pinned
# oracle re-derives the committed corpus in a scratch directory and any byte
# difference fails (exit 1); an oracle that cannot run here fails as
# UNVERIFIED (exit 2). Pins: scripts/oracle-pins.env and the lockfiles under
# research/; table in research/ORACLES.md.

SHELL := /bin/bash
CARGO ?= cargo
ROOT := ../..
RES := $(ROOT)/research/round25/ver

.PHONY: verify verify-full hygiene wasm test oracle-drift

verify: hygiene wasm test

hygiene:
	@grep -qx '#!\[no_std\]' src/lib.rs || { echo 'verdiff: src/lib.rs is not #![no_std]'; exit 1; }
	@grep -qx '#!\[forbid(unsafe_code)\]' src/lib.rs || { echo 'verdiff: missing #![forbid(unsafe_code)]'; exit 1; }
	@! grep -rnw unsafe src --include=*.rs || { echo 'verdiff: unsafe in src/'; exit 1; }
	@echo 'verdiff: no_std, forbid(unsafe_code), no unsafe blocks'

wasm:
	$(CARGO) build -q -p verdiff --lib --no-default-features --target wasm32-unknown-unknown
	@echo 'verdiff: wasm32-unknown-unknown no_std build ok'

LOG := $(ROOT)/target/verdiff-test.log
test:
	@mkdir -p $(ROOT)/target
	$(CARGO) test -q --release -p verdiff -- --nocapture > $(LOG) 2>&1 || { tail -60 $(LOG); exit 1; }
	@grep -oE '(oracle|compare|robustness|memory):.*' $(LOG)

verify-full: verify oracle-drift

oracle-drift:
	@$(ROOT)/scripts/oracle-drift.sh verdiff
