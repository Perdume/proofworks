# jsonguard gate. Run from the repository root as `make verify.jsonguard`,
# or here as `make verify`.
#
# verify (quick, no network; a few seconds):
#   hygiene   no_std + alloc, forbid(unsafe_code), no `unsafe` in src/
#             (zero external dependencies is checked by the root Makefile)
#   wasm      the library builds for wasm32-unknown-unknown without std
#   test      cargo test --release:
#             - number classifier: the 2^53 safe/unsafe-integer boundary,
#               f64 overflow, negative zero
#             - corpus oracle: hazards() flags exactly the 8 documents that Go
#               encoding/json, Python json.loads and Node JSON.parse read
#               differently (research/round17), and none of the convergent ones
#             - strict RFC 8259 parser accept/reject on every corpus case
#             - lossless: large integer tokens preserved exactly (never f64)
#
# verify-full re-runs the reference parsers if go/python3/node are present.

SHELL := /bin/bash
CARGO ?= cargo
ROOT := ../..
RES := $(ROOT)/research/round17/json

.PHONY: verify verify-full hygiene wasm test oracle-drift

verify: hygiene wasm test

hygiene:
	@grep -qx '#!\[no_std\]' src/lib.rs || { echo 'jsonguard: src/lib.rs is not #![no_std]'; exit 1; }
	@grep -qx '#!\[forbid(unsafe_code)\]' src/lib.rs || { echo 'jsonguard: missing #![forbid(unsafe_code)]'; exit 1; }
	@! grep -rnw unsafe src --include=*.rs || { echo 'jsonguard: unsafe in src/'; exit 1; }
	@echo 'jsonguard: no_std, forbid(unsafe_code), no unsafe blocks'

wasm:
	$(CARGO) build -q -p jsonguard --lib --no-default-features --target wasm32-unknown-unknown
	@echo 'jsonguard: wasm32-unknown-unknown no_std build ok'

LOG := $(ROOT)/target/jsonguard-test.log
test:
	@mkdir -p $(ROOT)/target
	$(CARGO) test -q --release -p jsonguard -- --nocapture > $(LOG) 2>&1 || { tail -50 $(LOG); exit 1; }
	@grep -oE '(detector|strict parser|lossless|robustness):.*' $(LOG)

verify-full: verify oracle-drift

oracle-drift:
	@command -v python3 >/dev/null && command -v node >/dev/null && command -v go >/dev/null || { \
	  echo 'jsonguard: oracle-drift needs go, python3 and node; skipping'; exit 0; }
	@cd $(RES) && python3 -I gen.py >/dev/null && python3 -I py_probe.py >/dev/null \
	  && node node_probe.js >/dev/null && go run go_probe.go >/dev/null \
	  && echo 'jsonguard: reference parsers re-ran; compare o_*.json under version control'
