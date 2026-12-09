# punycode gate. Run from the repository root as `make verify.punycode`, or
# here as `make verify`.
#
# verify (quick, no network; a few seconds):
#   hygiene   no_std + alloc, forbid(unsafe_code), no `unsafe` in src/
#   wasm      the library builds for wasm32-unknown-unknown without std
#   test      cargo test --release:
#             - oracle (encode): CPython "punycode" codec, round-trip verified
#               (node punycode.js agrees); RFC 3492 section 7.1 anchors.
#             - oracle (decode): CPython decode differential, including strings
#               CPython rejects (we reject them too).
#             - robustness: 1M random Unicode strings round-trip; 1M random
#               ASCII texts never panic the decoder.
#             - documented: round-trip, delimiter, empty, error cases.
#
# verify-full also runs oracle-drift (scripts/oracle-drift.sh punycode): the pinned
# oracle re-derives the committed corpus in a scratch directory and any byte
# difference fails (exit 1); an oracle that cannot run here fails as
# UNVERIFIED (exit 2). Pins: scripts/oracle-pins.env and the lockfiles under
# research/; table in research/ORACLES.md.

SHELL := /bin/bash
CARGO ?= cargo
ROOT := ../..
RES := $(ROOT)/research/round38/punycode

.PHONY: verify verify-full hygiene wasm test oracle-drift

verify: hygiene wasm test

hygiene:
	@grep -qx '#!\[no_std\]' src/lib.rs || { echo 'punycode: src/lib.rs is not #![no_std]'; exit 1; }
	@grep -qx '#!\[forbid(unsafe_code)\]' src/lib.rs || { echo 'punycode: missing #![forbid(unsafe_code)]'; exit 1; }
	@! grep -rnw unsafe src --include=*.rs || { echo 'punycode: unsafe in src/'; exit 1; }
	@echo 'punycode: no_std, forbid(unsafe_code), no unsafe blocks'

wasm:
	$(CARGO) build -q -p punycode --lib --no-default-features --target wasm32-unknown-unknown
	@echo 'punycode: wasm32-unknown-unknown no_std build ok'

LOG := $(ROOT)/target/punycode-test.log
test:
	@mkdir -p $(ROOT)/target
	$(CARGO) test -q --release -p punycode -- --nocapture > $(LOG) 2>&1 || { tail -60 $(LOG); exit 1; }
	@grep -oE '(oracle|robustness|documented):.*' $(LOG)

verify-full: verify oracle-drift

oracle-drift:
	@$(ROOT)/scripts/oracle-drift.sh punycode
