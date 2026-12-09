# checksum gate. Run from the repository root as `make verify.checksum`, or here
# as `make verify`.
#
# verify (quick, no network; a few seconds):
#   hygiene   no_std, forbid(unsafe_code), no `unsafe` in src/
#   wasm      the library builds for wasm32-unknown-unknown without std
#   test      cargo test --release:
#             - oracle: a differential against Go hash/crc32 (IEEE + Castagnoli),
#               hash/adler32 and hash/crc64 (ECMA), over structured inputs, all
#               256 single bytes, random inputs, and seeded large inputs up to
#               1 MB across the Adler-32 NMAX boundary (research/round43).
#               crc32 and adler32 are also cross-checked against Python zlib.
#             - robustness: chunked updates always equal the one-shot result;
#               byte-by-byte over the NMAX boundary; empty updates are no-ops;
#               200k random texts never panic.
#             - documented: RevEng check values, empty=(0,0,1,0), all four algos.
#
# verify-full re-derives the oracle (needs Go + python3 with zlib).

SHELL := /bin/bash
CARGO ?= cargo
ROOT := ../..
RES := $(ROOT)/research/round43/checksum

.PHONY: verify verify-full hygiene wasm test oracle-drift

verify: hygiene wasm test

hygiene:
	@grep -qx '#!\[no_std\]' src/lib.rs || { echo 'checksum: src/lib.rs is not #![no_std]'; exit 1; }
	@grep -qx '#!\[forbid(unsafe_code)\]' src/lib.rs || { echo 'checksum: missing #![forbid(unsafe_code)]'; exit 1; }
	@! grep -rnw unsafe src --include=*.rs || { echo 'checksum: unsafe in src/'; exit 1; }
	@echo 'checksum: no_std, forbid(unsafe_code), no unsafe blocks'

wasm:
	$(CARGO) build -q -p checksum --lib --no-default-features --target wasm32-unknown-unknown
	@echo 'checksum: wasm32-unknown-unknown no_std build ok'

LOG := $(ROOT)/target/checksum-test.log
test:
	@mkdir -p $(ROOT)/target
	$(CARGO) test -q --release -p checksum -- --nocapture > $(LOG) 2>&1 || { tail -60 $(LOG); exit 1; }
	@grep -oE '(oracle|robustness|documented):.*' $(LOG)

verify-full: verify oracle-drift

oracle-drift:
	@echo 'checksum: regenerate oracle from Go hash/* + Python zlib, then diff'
	@cd $(RES) && GOCACHE=$${GOCACHE:-/tmp/gocache-checksum} go run gen.go > cases.tsv && python3 -I gen.py
	@git --no-pager diff --stat crates/checksum/tests/corpus.rs || true
	@echo 'checksum: corpus regenerated; run `make verify.checksum` to re-check'
