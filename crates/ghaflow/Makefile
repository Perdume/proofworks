# ghaflow gates. Run from the repository root as `make verify.ghaflow`, or here as `make verify`.
#
#   make verify       quick gate (no network, a few seconds after the build):
#     hygiene         no_std, forbid(unsafe_code), no `unsafe` in src/
#                     (zero external dependencies is checked by the root Makefile)
#     nostd, wasm     the library builds without std, and for wasm32-unknown-unknown
#     test            cargo test --release:
#                     - docs: every matrix example in GitHub's documentation
#                     - oracle: every case recorded from real GitHub workflow runs
#                       (research/ghaflow/oracle/observed.json): job order, matrix
#                       values, display names, job totals, rejected matrices
#                     - robustness: 20,000 random matrices against an independent
#                       reference of the documented rules; 20,000 generated values
#                       through flow and block YAML; 120,000 mutated YAML/JSON
#                       inputs without a panic; alias bombs refused
#                     - cli: help, version, exit codes, --json shape
#   make verify-full  verify + oracle drift: observed.json re-derived byte for byte
#                     from the stored REST API answers (scripts/oracle-drift.sh ghaflow)
SHELL := /bin/bash
CARGO ?= cargo
ROOT := ../..
LOG := $(ROOT)/target/ghaflow-test.log

.PHONY: verify verify-full hygiene nostd wasm test oracle-drift

verify: hygiene nostd wasm test

hygiene:
	@grep -qx '#!\[no_std\]' src/lib.rs || { echo 'ghaflow: src/lib.rs is not #![no_std]'; exit 1; }
	@grep -qx '#!\[forbid(unsafe_code)\]' src/lib.rs || { echo 'ghaflow: missing #![forbid(unsafe_code)]'; exit 1; }
	@if grep -rnwE 'unsafe' src --include=*.rs | grep -v 'forbid(unsafe_code)'; then echo 'ghaflow: unsafe in src/'; exit 1; fi
	@echo 'ghaflow: no_std, forbid(unsafe_code), no unsafe blocks'

nostd:
	$(CARGO) build -q -p ghaflow --lib --no-default-features

wasm:
	$(CARGO) build -q -p ghaflow --lib --no-default-features --target wasm32-unknown-unknown
	@echo 'ghaflow: wasm32-unknown-unknown no_std build ok'

test:
	@mkdir -p $(ROOT)/target
	$(CARGO) test -q --release -p ghaflow -- --nocapture > $(LOG) 2>&1 || { tail -60 $(LOG); exit 1; }
	@grep -oE '(docs|oracle|robustness|cli): .*' $(LOG)
	@grep -E '^test result' $(LOG) | awk '{p+=$$4; f+=$$6} END {print "ghaflow: " p " tests passed, " f " failed"}'

verify-full: verify oracle-drift

oracle-drift:
	@$(ROOT)/scripts/oracle-drift.sh ghaflow
