# cspguard gate. Run from the repository root as `make verify.cspguard`,
# or here as `make verify`.
#
# verify (quick, no network, no browser):
#   hygiene   no_std + alloc, forbid(unsafe_code), no `unsafe` in src/
#             (zero external dependencies is checked by the root Makefile)
#   wasm      the library builds for wasm32-unknown-unknown without std
#   test      cargo test --release:
#             - oracle: the engine against Chromium 158 on the 6,750 recorded
#               cases (tests/data/cases.jsonl, tests/data/chromium.jsonl): the
#               same securitypolicyviolation events, the same operative
#               directives, the same outcome (request made, code ran, frame
#               rendered) and the same parse warnings on every case
#             - url: the URL parser against urlguard's WHATWG parser on 52,331
#               URLs and 16,872 relative references
#             - cli, unit tests, doc tests
#
# verify-full also runs oracle-drift (scripts/oracle-drift.sh cspguard): gen.py
# regenerates the cases and oracle.js re-runs every one of them in the headless
# shell of the pinned Chromium (ORACLE_CHROMIUM in scripts/oracle-pins.env), in a
# scratch directory; any byte difference fails (exit 1), an oracle that cannot
# run here fails as UNVERIFIED (exit 2). Needs python3, node 22 + npm, and
# network for npm ci and, if missing, the browser download.

SHELL := /bin/bash
CARGO ?= cargo
ROOT := ../..

.PHONY: verify verify-full hygiene wasm test oracle-drift

verify: hygiene wasm test

hygiene:
	@grep -qx '#!\[no_std\]' src/lib.rs || { echo 'cspguard: src/lib.rs is not #![no_std]'; exit 1; }
	@grep -qx '#!\[forbid(unsafe_code)\]' src/lib.rs || { echo 'cspguard: missing #![forbid(unsafe_code)]'; exit 1; }
	@# (the CSP keywords 'unsafe-inline' and friends are everywhere, so look for code)
	@! grep -rnE 'unsafe[[:space:]]*(\{|fn[[:space:]]|impl[[:space:]]|trait[[:space:]]|extern[[:space:]])' src --include=*.rs || { echo 'cspguard: unsafe in src/'; exit 1; }
	@echo 'cspguard: no_std, forbid(unsafe_code), no unsafe blocks'

wasm:
	$(CARGO) build -q -p cspguard --lib --no-default-features --target wasm32-unknown-unknown
	@echo 'cspguard: wasm32-unknown-unknown no_std build ok'

LOG := $(ROOT)/target/cspguard-test.log
test:
	@mkdir -p $(ROOT)/target
	$(CARGO) test -q --release -p cspguard -- --nocapture > $(LOG) 2>&1 || { tail -60 $(LOG); exit 1; }
	@grep -oE '(oracle|url): .*' $(LOG)
	@echo "cspguard: $$(grep -oE '^test result: ok\. [0-9]+ passed' $(LOG) | awk '{s+=$$4} END {print s}') tests passed"

verify-full: verify oracle-drift

oracle-drift:
	@$(ROOT)/scripts/oracle-drift.sh cspguard
