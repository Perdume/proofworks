# checkdigit gate. Run from the repository root as `make verify.checkdigit`, or
# here as `make verify`.
#
# verify (quick, no network; about 15 s):
#   hygiene   no_std, forbid(unsafe_code), no `unsafe` in src/
#   wasm      the library builds for wasm32-unknown-unknown without std
#   test      cargo test --release:
#             - oracle: every string of tests/data/oracle.tsv validates as
#               python-stdnum 2.2 (or the formula written independently in
#               research/checkdigit/oracle/gen.py) says, every payload's check
#               characters match, and every profile count of
#               tests/data/profiles.tsv (Python brute force over those
#               validators + a separate Python pair-state program) is equal.
#             - robustness: the three Rust profile programs (pair-state DP,
#               convolution, brute force) agree on every scheme at small
#               lengths; the IBAN layout automaton equals direct validation.
#             - documented: published examples (ISBN, EAN, ORCID/ISNI, IBAN,
#               LEI-style MOD 97-10, ISO 6346, CAS, ABA, VIN, Korean BRN/CRN),
#               known facts (Luhn misses 2/90 transpositions), cd32/cd36 catch
#               all five classes at n = 2..12, q10-l3 and q10-l4 claims.
#   codes     every code file in research/checkdigit/codes/ is re-checked
#             with `checkdigit code` against the classes its name claims, and
#             with the independent research/checkdigit/verify_code.py.
#   cert      the q=6 impossibility certificate is re-derived when kissat and
#             drat-trim are on PATH or in /tmp (otherwise its hashes are
#             listed and the step says SKIPPED).
#
# verify-full also re-runs the Python oracle (scripts/oracle-drift.sh checkdigit).

SHELL := /bin/bash
CARGO ?= cargo
ROOT := ../..
RES := $(ROOT)/research/checkdigit
BIN := $(ROOT)/target/release/checkdigit

.PHONY: verify verify-full hygiene wasm test codes cert oracle-drift

verify: hygiene wasm test codes cert

hygiene:
	@grep -qx '#!\[no_std\]' src/lib.rs || { echo 'checkdigit: src/lib.rs is not #![no_std]'; exit 1; }
	@grep -qx '#!\[forbid(unsafe_code)\]' src/lib.rs || { echo 'checkdigit: missing #![forbid(unsafe_code)]'; exit 1; }
	@! grep -rnw unsafe src --include=*.rs || { echo 'checkdigit: unsafe in src/'; exit 1; }
	@echo 'checkdigit: no_std, forbid(unsafe_code), no unsafe blocks'

wasm:
	$(CARGO) build -q -p checkdigit --lib --no-default-features --target wasm32-unknown-unknown
	@echo 'checkdigit: wasm32-unknown-unknown no_std build ok'

LOG := $(ROOT)/target/checkdigit-test.log
test:
	@mkdir -p $(ROOT)/target
	$(CARGO) test -q --release -p checkdigit -- --nocapture > $(LOG) 2>&1 || { tail -60 $(LOG); exit 1; }
	@grep -oE '(oracle|robustness|documented):.*' $(LOG)

codes:
	$(CARGO) build -q --release -p checkdigit
	@$(RES)/check_codes.sh $(BIN)

cert:
	@$(RES)/check_cert.sh

verify-full: verify oracle-drift

oracle-drift:
	@$(ROOT)/scripts/oracle-drift.sh checkdigit
