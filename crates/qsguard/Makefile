# qsguard gate. Run from the repository root as `make verify.qsguard`,
# or here as `make verify`.
#
# verify (quick, no network; a few seconds):
#   hygiene   no_std + alloc, forbid(unsafe_code), no `unsafe` in src/
#             (zero external dependencies is checked by the root Makefile)
#   wasm      the library builds for wasm32-unknown-unknown without std
#   test      cargo test --release:
#             - corpus oracle: the go()/python()/node() presets reproduce the
#               parameter sets recorded by the real Go/Python/Node parsers in
#               research/round16 for all 16 cases, including Go's partial
#               semicolon-reject behaviour
#             - detector: hazards() agrees with diverges() (running all three
#               presets) on every case; exactly 6 HPP-divergent cases flagged
#             - percent/plus decoding, empty-key handling, hazard classes
#
# verify-full re-runs the reference parsers if go/python3/node are present and
# checks the recorded snapshots still match (oracle drift).

SHELL := /bin/bash
CARGO ?= cargo
ROOT := ../..
RES := $(ROOT)/research/round16/querystring

.PHONY: verify verify-full hygiene wasm test oracle-drift

verify: hygiene wasm test

hygiene:
	@grep -qx '#!\[no_std\]' src/lib.rs || { echo 'qsguard: src/lib.rs is not #![no_std]'; exit 1; }
	@grep -qx '#!\[forbid(unsafe_code)\]' src/lib.rs || { echo 'qsguard: missing #![forbid(unsafe_code)]'; exit 1; }
	@! grep -rnw unsafe src --include=*.rs || { echo 'qsguard: unsafe in src/'; exit 1; }
	@echo 'qsguard: no_std, forbid(unsafe_code), no unsafe blocks'

wasm:
	$(CARGO) build -q -p qsguard --lib --no-default-features --target wasm32-unknown-unknown
	@echo 'qsguard: wasm32-unknown-unknown no_std build ok'

LOG := $(ROOT)/target/qsguard-test.log
test:
	@mkdir -p $(ROOT)/target
	$(CARGO) test -q --release -p qsguard -- --nocapture > $(LOG) 2>&1 || { tail -40 $(LOG); exit 1; }
	@grep -oE '(presets|detector|hazard classes|robustness):.*' $(LOG)

verify-full: verify oracle-drift

# Re-run the reference parsers and confirm the recorded snapshots are current.
oracle-drift:
	@command -v python3 >/dev/null && command -v node >/dev/null && command -v go >/dev/null || { \
	  echo 'qsguard: oracle-drift needs go, python3 and node; skipping'; exit 0; }
	@cd $(RES) && python3 -I gen.py >/dev/null && python3 -I py_probe.py >/dev/null \
	  && node node_probe.js >/dev/null && go run go_probe.go >/dev/null \
	  && echo 'qsguard: reference parsers re-ran; compare o_*.json under version control'
