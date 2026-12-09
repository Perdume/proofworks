# jcs gate. Run from the repository root as `make verify.jcs`, or here as
# `make verify`.
#
# verify (quick, no network; a few seconds):
#   hygiene   no_std + alloc, forbid(unsafe_code), no `unsafe` in src/
#   wasm      the library builds for wasm32-unknown-unknown without std
#   test      cargo test --release:
#             - oracle (file vectors): the official cyberphone/json-
#               canonicalization testdata (RFC 8785) input->output pairs, byte
#               exact (research/round36).
#             - oracle (numbers): 30k ECMAScript number-formatting cases
#               differential against node JSON.stringify.
#             - robustness: 500k random texts never panic the parser and
#               canonicalization is idempotent; 1M random doubles format without
#               panic and finite values round-trip exactly.
#             - documented: whitespace removal, UTF-16 key order, escaping.
#
# verify-full re-fetches the official vectors and the number differential.

SHELL := /bin/bash
CARGO ?= cargo
ROOT := ../..
RES := $(ROOT)/research/round36/jcs

.PHONY: verify verify-full hygiene wasm test oracle-drift

verify: hygiene wasm test

hygiene:
	@grep -qx '#!\[no_std\]' src/lib.rs || { echo 'jcs: src/lib.rs is not #![no_std]'; exit 1; }
	@grep -qx '#!\[forbid(unsafe_code)\]' src/lib.rs || { echo 'jcs: missing #![forbid(unsafe_code)]'; exit 1; }
	@! grep -rnw unsafe src --include=*.rs || { echo 'jcs: unsafe in src/'; exit 1; }
	@echo 'jcs: no_std, forbid(unsafe_code), no unsafe blocks'

wasm:
	$(CARGO) build -q -p jcs --lib --no-default-features --target wasm32-unknown-unknown
	@echo 'jcs: wasm32-unknown-unknown no_std build ok'

LOG := $(ROOT)/target/jcs-test.log
test:
	@mkdir -p $(ROOT)/target
	$(CARGO) test -q --release -p jcs -- --nocapture > $(LOG) 2>&1 || { tail -60 $(LOG); exit 1; }
	@grep -oE '(oracle|robustness|documented):.*' $(LOG)

verify-full: verify oracle-drift

oracle-drift:
	@echo 'jcs: re-fetch official vectors + regenerate number differential (needs network + node), then gen.py'
	@cd $(RES) && bash fetch.sh && python3 -I gen.py
	@git --no-pager diff --stat crates/jcs/tests/corpus.rs || true
	@echo 'jcs: corpus regenerated; run `make verify.jcs` to re-check'
