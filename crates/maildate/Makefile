# maildate gate. Run from the repository root as `make verify.maildate`, or
# here as `make verify`.
#
# verify (quick, no network; a few seconds):
#   hygiene   no_std + alloc, forbid(unsafe_code), no `unsafe` in src/
#   wasm      the library builds for wasm32-unknown-unknown without std
#   test      cargo test --release:
#             - oracle: a differential against CPython
#               email.utils.parsedate_to_datetime (RFC 5322 §3.3/§4.3), over
#               structured inputs, all months/zones, 2/3/4-digit years, RFC 850
#               dash form, comments, merged time+tz, calendar edges, and 6000
#               randomized dates (research/round44).
#             - robustness: 500k random token sequences never panic; 1M instants
#               (years 0100..=9999) format and parse back exactly.
#             - documented: obs-zone table, 68/69 pivot, HHMM offsets, -0000.
#
# verify-full re-derives the oracle (needs python3) and runs the Go net/mail
# cross-check (needs go): where Go also parses, it agrees on the instant.

SHELL := /bin/bash
CARGO ?= cargo
ROOT := ../..
RES := $(ROOT)/research/round44/maildate

.PHONY: verify verify-full hygiene wasm test oracle-drift go-crosscheck

verify: hygiene wasm test

hygiene:
	@grep -qx '#!\[no_std\]' src/lib.rs || { echo 'maildate: src/lib.rs is not #![no_std]'; exit 1; }
	@grep -qx '#!\[forbid(unsafe_code)\]' src/lib.rs || { echo 'maildate: missing #![forbid(unsafe_code)]'; exit 1; }
	@! grep -rnw unsafe src --include=*.rs || { echo 'maildate: unsafe in src/'; exit 1; }
	@echo 'maildate: no_std, forbid(unsafe_code), no unsafe blocks'

wasm:
	$(CARGO) build -q -p maildate --lib --no-default-features --target wasm32-unknown-unknown
	@echo 'maildate: wasm32-unknown-unknown no_std build ok'

LOG := $(ROOT)/target/maildate-test.log
test:
	@mkdir -p $(ROOT)/target
	$(CARGO) test -q --release -p maildate -- --nocapture > $(LOG) 2>&1 || { tail -60 $(LOG); exit 1; }
	@grep -oE '(oracle|robustness|documented):.*' $(LOG)

verify-full: verify oracle-drift go-crosscheck

oracle-drift:
	@echo 'maildate: regenerate oracle from CPython email.utils, then diff'
	@cd $(RES) && python3 -I gen.py
	@git --no-pager diff --stat crates/maildate/tests/corpus.rs || true
	@echo 'maildate: corpus regenerated; run `make verify.maildate` to re-check'

go-crosscheck:
	@echo 'maildate: cross-check against Go net/mail on the subset it also parses'
	@cd $(RES) && GOCACHE=$${GOCACHE:-/tmp/gocache-maildate} go run gen.go > go_out.tsv && python3 -I xcheck.py
