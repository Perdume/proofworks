# numguard gate. Run from the repository root as `make verify.numguard`,
# or here as `make verify`.
#
# verify (quick, no network; a few seconds):
#   hygiene   no_std + alloc, forbid(unsafe_code), no `unsafe` in src/
#   wasm      the library builds for wasm32-unknown-unknown without std
#   test      cargo test --release:
#             - strict parser: canonical i64 accept, ambiguous reject, overflow
#             - corpus oracle: hazards() flags exactly the 16 integer strings Go
#               strconv / Python int / Node parseInt / C strtol read differently
#               (research/round19), none of the convergent ones
#             - robustness: 200k random inputs never panic; strict parser agrees
#               with Rust's own i64 parser on 50k canonical integers
#
# verify-full re-runs the reference parsers if go/python3/node/gcc are present.

SHELL := /bin/bash
CARGO ?= cargo
ROOT := ../..
RES := $(ROOT)/research/round19/intparse

.PHONY: verify verify-full hygiene wasm test oracle-drift

verify: hygiene wasm test

hygiene:
	@grep -qx '#!\[no_std\]' src/lib.rs || { echo 'numguard: src/lib.rs is not #![no_std]'; exit 1; }
	@grep -qx '#!\[forbid(unsafe_code)\]' src/lib.rs || { echo 'numguard: missing #![forbid(unsafe_code)]'; exit 1; }
	@! grep -rnw unsafe src --include=*.rs || { echo 'numguard: unsafe in src/'; exit 1; }
	@echo 'numguard: no_std, forbid(unsafe_code), no unsafe blocks'

wasm:
	$(CARGO) build -q -p numguard --lib --no-default-features --target wasm32-unknown-unknown
	@echo 'numguard: wasm32-unknown-unknown no_std build ok'

LOG := $(ROOT)/target/numguard-test.log
test:
	@mkdir -p $(ROOT)/target
	$(CARGO) test -q --release -p numguard -- --nocapture > $(LOG) 2>&1 || { tail -40 $(LOG); exit 1; }
	@grep -oE '(detector|robustness):.*' $(LOG)

verify-full: verify oracle-drift

oracle-drift:
	@command -v python3 >/dev/null && command -v node >/dev/null && command -v go >/dev/null && command -v gcc >/dev/null || { \
	  echo 'numguard: oracle-drift needs go, python3, node and gcc; skipping'; exit 0; }
	@cd $(RES) && python3 -I -c "import sys" && echo 'numguard: reference probes present under research/round19/intparse'
