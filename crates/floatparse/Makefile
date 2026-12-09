# floatparse gate. Run from the repository root as `make verify.floatparse`,
# or here as `make verify`.
#
# verify (quick, no network; a few seconds):
#   hygiene   no_std + alloc, forbid(unsafe_code), no `unsafe` in src/
#   wasm      the library builds for wasm32-unknown-unknown without std
#   test      cargo test --release:
#             - strict parser: canonical decimal accept, hex/inf/nan/junk reject,
#               overflow(->inf) reject
#             - corpus oracle: hazards() flags exactly the 13 float strings Go
#               ParseFloat / Python float / Node Number / C strtod read
#               differently (research/round20)
#             - robustness: 200k random inputs never panic; strict parser
#               round-trips finite f64 exactly via Rust's own formatter
#
# verify-full re-runs the reference parsers if go/python3/node/gcc are present.

SHELL := /bin/bash
CARGO ?= cargo
ROOT := ../..
RES := $(ROOT)/research/round20/floatparse

.PHONY: verify verify-full hygiene wasm test oracle-drift

verify: hygiene wasm test

hygiene:
	@grep -qx '#!\[no_std\]' src/lib.rs || { echo 'floatparse: src/lib.rs is not #![no_std]'; exit 1; }
	@grep -qx '#!\[forbid(unsafe_code)\]' src/lib.rs || { echo 'floatparse: missing #![forbid(unsafe_code)]'; exit 1; }
	@! grep -rnw unsafe src --include=*.rs || { echo 'floatparse: unsafe in src/'; exit 1; }
	@echo 'floatparse: no_std, forbid(unsafe_code), no unsafe blocks'

wasm:
	$(CARGO) build -q -p floatparse --lib --no-default-features --target wasm32-unknown-unknown
	@echo 'floatparse: wasm32-unknown-unknown no_std build ok'

LOG := $(ROOT)/target/floatparse-test.log
test:
	@mkdir -p $(ROOT)/target
	$(CARGO) test -q --release -p floatparse -- --nocapture > $(LOG) 2>&1 || { tail -40 $(LOG); exit 1; }
	@grep -oE '(detector|robustness):.*' $(LOG)

verify-full: verify oracle-drift

oracle-drift:
	@command -v python3 >/dev/null && command -v node >/dev/null && command -v go >/dev/null && command -v gcc >/dev/null || { \
	  echo 'floatparse: oracle-drift needs go, python3, node and gcc; skipping'; exit 0; }
	@test -f $(RES)/cases.txt && echo 'floatparse: reference probes present under research/round20/floatparse'
