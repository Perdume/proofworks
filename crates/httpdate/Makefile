# httpdate gate. Run from the repository root as `make verify.httpdate`, or here
# as `make verify`.
#
# verify (quick, no network; a few seconds):
#   hygiene   no_std + alloc, forbid(unsafe_code), no `unsafe` in src/
#   wasm      the library builds for wasm32-unknown-unknown without std
#   test      cargo test --release:
#             - oracle: a differential against Go net/http.ParseTime (RFC 9110
#               §5.6.7) + http.TimeFormat, over all three date formats and
#               structural invalids (research/round42).
#             - robustness: 3M random texts never panic; 2M random instants
#               (years 0..=9999) format and parse back exactly.
#             - documented: the three formats, GMT-only, calendar and 2-digit
#               year rules.
#
# verify-full re-derives the oracle (needs Go + python3).

SHELL := /bin/bash
CARGO ?= cargo
ROOT := ../..
RES := $(ROOT)/research/round42/httpdate

.PHONY: verify verify-full hygiene wasm test oracle-drift

verify: hygiene wasm test

hygiene:
	@grep -qx '#!\[no_std\]' src/lib.rs || { echo 'httpdate: src/lib.rs is not #![no_std]'; exit 1; }
	@grep -qx '#!\[forbid(unsafe_code)\]' src/lib.rs || { echo 'httpdate: missing #![forbid(unsafe_code)]'; exit 1; }
	@! grep -rnw unsafe src --include=*.rs || { echo 'httpdate: unsafe in src/'; exit 1; }
	@echo 'httpdate: no_std, forbid(unsafe_code), no unsafe blocks'

wasm:
	$(CARGO) build -q -p httpdate --lib --no-default-features --target wasm32-unknown-unknown
	@echo 'httpdate: wasm32-unknown-unknown no_std build ok'

LOG := $(ROOT)/target/httpdate-test.log
test:
	@mkdir -p $(ROOT)/target
	$(CARGO) test -q --release -p httpdate -- --nocapture > $(LOG) 2>&1 || { tail -60 $(LOG); exit 1; }
	@grep -oE '(oracle|robustness|documented):.*' $(LOG)

verify-full: verify oracle-drift

oracle-drift:
	@echo 'httpdate: regenerate oracle from Go net/http (needs go + python3), then diff'
	@cd $(RES) && GOCACHE=$${GOCACHE:-/tmp/gocache-httpdate} go run gen.go > cases.tsv && python3 -I gen.py
	@git --no-pager diff --stat crates/httpdate/tests/corpus.rs || true
	@echo 'httpdate: corpus regenerated; run `make verify.httpdate` to re-check'
