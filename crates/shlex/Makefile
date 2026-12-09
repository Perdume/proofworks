# shlex gate. Run from the repository root as `make verify.shlex`, or here as
# `make verify`.
#
# verify (quick, no network; a few seconds):
#   hygiene   no_std + alloc, forbid(unsafe_code), no `unsafe` in src/
#   wasm      the library builds for wasm32-unknown-unknown without std
#   test      cargo test --release:
#             - oracle: a differential against Python shlex.split / shlex.quote
#               over structured + random inputs, including the ValueError paths
#               (research/round50).
#             - robustness: split(join(parts)) == parts for random arg lists;
#               500k random strings split without panic.
#             - documented: quotes, escapes, errors, quote/join round-trip.
#
# verify-full re-derives the oracle (needs python3).

SHELL := /bin/bash
CARGO ?= cargo
ROOT := ../..
RES := $(ROOT)/research/round50/shlex

.PHONY: verify verify-full hygiene wasm test oracle-drift

verify: hygiene wasm test

hygiene:
	@grep -qx '#!\[no_std\]' src/lib.rs || { echo 'shlex: src/lib.rs is not #![no_std]'; exit 1; }
	@grep -qx '#!\[forbid(unsafe_code)\]' src/lib.rs || { echo 'shlex: missing #![forbid(unsafe_code)]'; exit 1; }
	@! grep -rnw unsafe src --include=*.rs || { echo 'shlex: unsafe in src/'; exit 1; }
	@echo 'shlex: no_std, forbid(unsafe_code), no unsafe blocks'

wasm:
	$(CARGO) build -q -p shlex --lib --no-default-features --target wasm32-unknown-unknown
	@echo 'shlex: wasm32-unknown-unknown no_std build ok'

LOG := $(ROOT)/target/shlex-test.log
test:
	@mkdir -p $(ROOT)/target
	$(CARGO) test -q --release -p shlex -- --nocapture > $(LOG) 2>&1 || { tail -60 $(LOG); exit 1; }
	@grep -oE '(oracle|robustness|documented):.*' $(LOG)

verify-full: verify oracle-drift

oracle-drift:
	@echo 'shlex: regenerate oracle from Python shlex.split/quote, then diff'
	@cd $(RES) && python3 -I gen.py
	@git --no-pager diff --stat crates/shlex/tests/corpus.rs || true
	@echo 'shlex: corpus regenerated; run `make verify.shlex` to re-check'
