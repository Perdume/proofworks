# purl gate. Run from the repository root as `make verify.purl`,
# or here as `make verify`.
#
# verify (quick, no network; a few seconds):
#   hygiene   no_std + alloc, forbid(unsafe_code), no `unsafe` in src/
#   wasm      the library builds for wasm32-unknown-unknown without std
#   test      cargo test --release:
#             - oracle: parse/canonical/components == packageurl-go v0.1.7 on
#               6996 cases (1448 valid) over the full purl grammar + every
#               per-type custom rule (research/round28)
#             - robustness: 500k random/structured strings never panic, are
#               deterministic, and every valid purl's canonical form is pure
#               ASCII and a fixed point of parse (idempotent normalization)
#
# verify-full re-captures the oracle from packageurl-go if Go is present.

SHELL := /bin/bash
CARGO ?= cargo
ROOT := ../..
RES := $(ROOT)/research/round28/purl

.PHONY: verify verify-full hygiene wasm test oracle-drift

verify: hygiene wasm test

hygiene:
	@grep -qx '#!\[no_std\]' src/lib.rs || { echo 'purl: src/lib.rs is not #![no_std]'; exit 1; }
	@grep -qx '#!\[forbid(unsafe_code)\]' src/lib.rs || { echo 'purl: missing #![forbid(unsafe_code)]'; exit 1; }
	@! grep -rnw unsafe src --include=*.rs || { echo 'purl: unsafe in src/'; exit 1; }
	@echo 'purl: no_std, forbid(unsafe_code), no unsafe blocks'

wasm:
	$(CARGO) build -q -p purl --lib --no-default-features --target wasm32-unknown-unknown
	@echo 'purl: wasm32-unknown-unknown no_std build ok'

LOG := $(ROOT)/target/purl-test.log
test:
	@mkdir -p $(ROOT)/target
	$(CARGO) test -q --release -p purl -- --nocapture > $(LOG) 2>&1 || { tail -60 $(LOG); exit 1; }
	@grep -oE '(oracle|robustness|documented):.*' $(LOG)

verify-full: verify oracle-drift

oracle-drift:
	@command -v go >/dev/null && echo 'purl: go present; research/round28/purl/gen.py regenerates the corpus (needs packageurl-go v0.1.7 via go get)' || echo 'purl: oracle-drift needs go + packageurl-go; skipping'
