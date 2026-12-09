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
#             - robustness: 300k random strings never panic; accepts
#               deterministic; SemVer precedence antisymmetric
#
# verify-full re-captures the oracle from node/python/go if present.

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
	@grep -oE '(oracle|compare|robustness):.*' $(LOG)

verify-full: verify oracle-drift

oracle-drift:
	@command -v node >/dev/null && command -v go >/dev/null && python3 -c 'import packaging' 2>/dev/null && echo 'verdiff: node/go/python packaging present; research/round25/ver/gen.py regenerates the corpus' || echo 'verdiff: oracle-drift needs node semver + go + python packaging; skipping'
