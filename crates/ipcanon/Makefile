# ipcanon gate. Run from the repository root as `make verify.ipcanon`, or here
# as `make verify`.
#
# verify (quick, no network; a few seconds):
#   hygiene   no_std + alloc, forbid(unsafe_code), no `unsafe` in src/
#   wasm      the library builds for wasm32-unknown-unknown without std
#   test      cargo test --release:
#             - oracle: CPython ipaddress differential (RFC 5952 .compressed;
#               Go net/netip agrees) over many spellings per address, plus
#               invalid inputs ipaddress rejects (research/round39).
#             - robustness: 2M random texts never panic and canonicalization is
#               idempotent; 1M random addresses canonicalize and parse back.
#             - documented: compression, mapped dotted-quad, strict parse rules.
#
# verify-full re-derives the CPython oracle corpus (needs python3).

SHELL := /bin/bash
CARGO ?= cargo
ROOT := ../..
RES := $(ROOT)/research/round39/ipcanon
RES_PREFIX := $(ROOT)/research/round40/ipprefix

.PHONY: verify verify-full hygiene wasm test oracle-drift

verify: hygiene wasm test

hygiene:
	@grep -qx '#!\[no_std\]' src/lib.rs || { echo 'ipcanon: src/lib.rs is not #![no_std]'; exit 1; }
	@grep -qx '#!\[forbid(unsafe_code)\]' src/lib.rs || { echo 'ipcanon: missing #![forbid(unsafe_code)]'; exit 1; }
	@! grep -rnw unsafe src --include=*.rs || { echo 'ipcanon: unsafe in src/'; exit 1; }
	@echo 'ipcanon: no_std, forbid(unsafe_code), no unsafe blocks'

wasm:
	$(CARGO) build -q -p ipcanon --lib --no-default-features --target wasm32-unknown-unknown
	@echo 'ipcanon: wasm32-unknown-unknown no_std build ok'

LOG := $(ROOT)/target/ipcanon-test.log
test:
	@mkdir -p $(ROOT)/target
	$(CARGO) test -q --release -p ipcanon -- --nocapture > $(LOG) 2>&1 || { tail -60 $(LOG); exit 1; }
	@grep -oE '(oracle|robustness|documented):.*' $(LOG)

verify-full: verify oracle-drift

oracle-drift:
	@echo 'ipcanon: regenerate CPython oracle corpora (needs python3), then diff'
	@cd $(RES) && python3 -I gen.py
	@cd $(RES_PREFIX) && python3 -I gen.py
	@git --no-pager diff --stat crates/ipcanon/tests/corpus.rs crates/ipcanon/tests/prefix_corpus.rs || true
	@echo 'ipcanon: corpora regenerated; run `make verify.ipcanon` to re-check'
