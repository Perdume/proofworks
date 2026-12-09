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
# verify-full also runs oracle-drift (scripts/oracle-drift.sh maildate): the pinned
# oracle re-derives the committed corpus in a scratch directory and any byte
# difference fails (exit 1); an oracle that cannot run here fails as
# UNVERIFIED (exit 2). Pins: scripts/oracle-pins.env and the lockfiles under
# research/; table in research/ORACLES.md.

SHELL := /bin/bash
CARGO ?= cargo
ROOT := ../..
RES := $(ROOT)/research/round44/maildate

.PHONY: verify verify-full hygiene wasm test oracle-drift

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

verify-full: verify oracle-drift

oracle-drift:
	@$(ROOT)/scripts/oracle-drift.sh maildate
