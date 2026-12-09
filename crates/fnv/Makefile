# fnv gate. Run from the repository root as `make verify.fnv`, or here as
# `make verify`.
#
# verify (quick, no network; a few seconds):
#   hygiene   no_std, forbid(unsafe_code), no `unsafe` in src/
#   wasm      the library builds for wasm32-unknown-unknown without std
#   test      cargo test --release:
#             - oracle: a differential against Go hash/fnv (New32/New32a,
#               New64/New64a, New128/New128a) over structured + random inputs
#               (research/round49). All six variants, hashes carried as hex.
#             - robustness: 1M random inputs self-consistency (one-shot ==
#               chunked streaming) across all six variants.
#             - documented: FNV offset bases, known test vectors, Hasher impl.
#
# verify-full re-derives the oracle (needs go).

SHELL := /bin/bash
CARGO ?= cargo
ROOT := ../..
RES := $(ROOT)/research/round49/fnv

.PHONY: verify verify-full hygiene wasm test oracle-drift

verify: hygiene wasm test

hygiene:
	@grep -qx '#!\[no_std\]' src/lib.rs || { echo 'fnv: src/lib.rs is not #![no_std]'; exit 1; }
	@grep -qx '#!\[forbid(unsafe_code)\]' src/lib.rs || { echo 'fnv: missing #![forbid(unsafe_code)]'; exit 1; }
	@! grep -rnw unsafe src --include=*.rs || { echo 'fnv: unsafe in src/'; exit 1; }
	@echo 'fnv: no_std, forbid(unsafe_code), no unsafe blocks'

wasm:
	$(CARGO) build -q -p fnv --lib --no-default-features --target wasm32-unknown-unknown
	@echo 'fnv: wasm32-unknown-unknown no_std build ok'

LOG := $(ROOT)/target/fnv-test.log
test:
	@mkdir -p $(ROOT)/target
	$(CARGO) test -q --release -p fnv -- --nocapture > $(LOG) 2>&1 || { tail -60 $(LOG); exit 1; }
	@grep -oE '(oracle|robustness|documented):.*' $(LOG)

verify-full: verify oracle-drift

oracle-drift:
	@echo 'fnv: regenerate oracle from Go hash/fnv, then diff'
	@cd $(RES) && go run gen.go
	@git --no-pager diff --stat crates/fnv/tests/corpus.rs || true
	@echo 'fnv: corpus regenerated; run `make verify.fnv` to re-check'
