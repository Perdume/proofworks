# cbor gate. Run from the repository root as `make verify.cbor`,
# or here as `make verify`.
#
# verify (quick, no network; a few seconds):
#   hygiene   no_std + alloc, forbid(unsafe_code), no `unsafe` in src/
#   wasm      the library builds for wasm32-unknown-unknown without std
#   test      cargo test --release:
#             - oracle: the official RFC 8949 Appendix A test vectors (82
#               vectors, 17 non-preferred). Decode + Core-Deterministic encode
#               checked together: each vector decodes, re-encodes byte-exact to
#               its canonical form, and (where published) its diagnostic
#               notation matches (research/round33).
#             - robustness: 500k random byte strings never panic the decoder
#               and canonical encoding is idempotent; 200k constructed values
#               survive encode -> decode -> encode unchanged.
#             - documented: shortest-float, deterministic map order, nesting.
#
# verify-full also runs oracle-drift (scripts/oracle-drift.sh cbor): the pinned
# oracle re-derives the committed corpus in a scratch directory and any byte
# difference fails (exit 1); an oracle that cannot run here fails as
# UNVERIFIED (exit 2). Pins: scripts/oracle-pins.env and the lockfiles under
# research/; table in research/ORACLES.md.

SHELL := /bin/bash
CARGO ?= cargo
ROOT := ../..
RES := $(ROOT)/research/round33/cbor

.PHONY: verify verify-full hygiene wasm test oracle-drift

verify: hygiene wasm test

hygiene:
	@grep -qx '#!\[no_std\]' src/lib.rs || { echo 'cbor: src/lib.rs is not #![no_std]'; exit 1; }
	@grep -qx '#!\[forbid(unsafe_code)\]' src/lib.rs || { echo 'cbor: missing #![forbid(unsafe_code)]'; exit 1; }
	@! grep -rnw unsafe src --include=*.rs || { echo 'cbor: unsafe in src/'; exit 1; }
	@echo 'cbor: no_std, forbid(unsafe_code), no unsafe blocks'

wasm:
	$(CARGO) build -q -p cbor --lib --no-default-features --target wasm32-unknown-unknown
	@echo 'cbor: wasm32-unknown-unknown no_std build ok'

LOG := $(ROOT)/target/cbor-test.log
test:
	@mkdir -p $(ROOT)/target
	$(CARGO) test -q --release -p cbor -- --nocapture > $(LOG) 2>&1 || { tail -60 $(LOG); exit 1; }
	@grep -oE '(oracle|robustness|documented):.*' $(LOG)

verify-full: verify oracle-drift

oracle-drift:
	@$(ROOT)/scripts/oracle-drift.sh cbor
