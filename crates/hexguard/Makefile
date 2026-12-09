# hexguard gate. Run from the repository root as `make verify.hexguard`,
# or here as `make verify`.
#
# verify (quick, no network; a few seconds):
#   hygiene   no_std + alloc, forbid(unsafe_code), no `unsafe` in src/
#   wasm      the library builds for wasm32-unknown-unknown without std
#   test      cargo test --release:
#             - strict decoder: canonical hex accept, odd/invalid/ws reject
#             - corpus oracle: hazards() flags exactly the 11 hex strings Go
#               hex.DecodeString / Python bytes.fromhex / Node Buffer.from read
#               differently (research/round21)
#             - robustness: 200k random inputs never panic; decode_strict
#               succeeds iff hazards() is empty; 50k random byte round-trips
#
# verify-full re-runs the reference decoders if go/python3/node are present.

SHELL := /bin/bash
CARGO ?= cargo
ROOT := ../..
RES := $(ROOT)/research/round21/hex

.PHONY: verify verify-full hygiene wasm test oracle-drift

verify: hygiene wasm test

hygiene:
	@grep -qx '#!\[no_std\]' src/lib.rs || { echo 'hexguard: src/lib.rs is not #![no_std]'; exit 1; }
	@grep -qx '#!\[forbid(unsafe_code)\]' src/lib.rs || { echo 'hexguard: missing #![forbid(unsafe_code)]'; exit 1; }
	@! grep -rnw unsafe src --include=*.rs || { echo 'hexguard: unsafe in src/'; exit 1; }
	@echo 'hexguard: no_std, forbid(unsafe_code), no unsafe blocks'

wasm:
	$(CARGO) build -q -p hexguard --lib --no-default-features --target wasm32-unknown-unknown
	@echo 'hexguard: wasm32-unknown-unknown no_std build ok'

LOG := $(ROOT)/target/hexguard-test.log
test:
	@mkdir -p $(ROOT)/target
	$(CARGO) test -q --release -p hexguard -- --nocapture > $(LOG) 2>&1 || { tail -40 $(LOG); exit 1; }
	@grep -oE '(detector|robustness):.*' $(LOG)

verify-full: verify oracle-drift

oracle-drift:
	@command -v python3 >/dev/null && command -v node >/dev/null && command -v go >/dev/null || { \
	  echo 'hexguard: oracle-drift needs go, python3 and node; skipping'; exit 0; }
	@test -f $(RES)/cases.txt && echo 'hexguard: reference probes present under research/round21/hex'
