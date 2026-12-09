# jsonpatch gate. Run from the repository root as `make verify.jsonpatch`,
# or here as `make verify`.
#
# verify (quick, no network; a few seconds):
#   hygiene   no_std + alloc, forbid(unsafe_code), no `unsafe` in src/
#   wasm      the library builds for wasm32-unknown-unknown without std
#   test      cargo test --release:
#             - oracle: the official json-patch/json-patch-tests suite
#               (RFC 6902, 108 cases: 74 success, 34 error; 4 disabled skipped).
#               doc+patch are parsed with the crate's own JSON parser, the patch
#               applied, and the result deep-compared (order-independent for
#               objects) to the suite's expected (research/round34).
#             - robustness: 500k random texts never panic the parser and
#               serialize round-trips; 300k random patches on random docs never
#               panic and never corrupt.
#             - documented: RFC 6901 pointer escaping, RFC 6902 move/test.
#
# verify-full re-fetches the official suite JSON and regenerates the corpus.

SHELL := /bin/bash
CARGO ?= cargo
ROOT := ../..
RES := $(ROOT)/research/round34/jsonpatch

.PHONY: verify verify-full hygiene wasm test oracle-drift

verify: hygiene wasm test

hygiene:
	@grep -qx '#!\[no_std\]' src/lib.rs || { echo 'jsonpatch: src/lib.rs is not #![no_std]'; exit 1; }
	@grep -qx '#!\[forbid(unsafe_code)\]' src/lib.rs || { echo 'jsonpatch: missing #![forbid(unsafe_code)]'; exit 1; }
	@! grep -rnw unsafe src --include=*.rs || { echo 'jsonpatch: unsafe in src/'; exit 1; }
	@echo 'jsonpatch: no_std, forbid(unsafe_code), no unsafe blocks'

wasm:
	$(CARGO) build -q -p jsonpatch --lib --no-default-features --target wasm32-unknown-unknown
	@echo 'jsonpatch: wasm32-unknown-unknown no_std build ok'

LOG := $(ROOT)/target/jsonpatch-test.log
test:
	@mkdir -p $(ROOT)/target
	$(CARGO) test -q --release -p jsonpatch -- --nocapture > $(LOG) 2>&1 || { tail -60 $(LOG); exit 1; }
	@grep -oE '(oracle|robustness|documented):.*' $(LOG)

verify-full: verify oracle-drift

oracle-drift:
	@echo 'jsonpatch: re-fetch the official suite and regenerate with research/round34/jsonpatch/gen.py (needs network for the JSON)'
	@cd $(RES) && bash fetch.sh && python3 -I gen.py
	@git --no-pager diff --stat crates/jsonpatch/tests/corpus.rs || true
	@echo 'jsonpatch: corpus regenerated; run `make verify.jsonpatch` to re-check'
