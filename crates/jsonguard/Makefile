# jsonguard gate. Run from the repository root as `make verify.jsonguard`,
# or here as `make verify`.
#
# verify (quick, no network; a few seconds):
#   hygiene   no_std + alloc, forbid(unsafe_code), no `unsafe` in src/
#             (zero external dependencies is checked by the root Makefile)
#   wasm      the library builds for wasm32-unknown-unknown without std
#   test      cargo test --release:
#             - number classifier: the 2^53 safe/unsafe-integer boundary,
#               f64 overflow, the integer -0
#             - corpus oracle: hazards() flags exactly the 8 documents that Go
#               encoding/json, Python json.loads and Node JSON.parse read
#               differently (research/round17), and of the convergent ones only
#               bom_prefix, which parts them as bytes and not as text
#             - strict RFC 8259 parser accept/reject on every corpus case;
#               a string's bytes are accepted exactly when they are UTF-8
#               (RFC 3629), as std's from_utf8 judges 1.3 million of them
#             - lossless: large integer tokens preserved exactly (never f64)
#             - nesting: DeepNesting on exactly the recorded documents that Go,
#               Python and Node do not all read (five shapes at ten depths;
#               Python refuses from 9,999 levels, Go from 10,001, Node none of
#               those tried), and the documented limits are the recorded ones
#             - robustness: 200k random inputs never panic; the strict parser
#               reads 128 levels and answers DepthLimit at the next bracket;
#               the detector answers documents nested 1,000,000 deep on a
#               256 KiB stack
#             - validate: parse's answer (error kind and byte) on every
#               generated document parse judges, and a recursive parser's
#               without a depth limit on those deeper than 128 levels; a
#               million levels validated on a 256 KiB stack
#             - bytes: what eight ways of reading JSON in Go, Python and Node
#               made of 70 documents as bytes (byte order marks, UTF-16 and
#               UTF-32, bytes that are not UTF-8, data after the value;
#               tests/data/bytes-record.tsv): a document is flagged exactly
#               when they part on it, but for those tests/bytes.rs still lists
#               as not flagged yet (GAPS.md G29)
#             - command: `jsonguard detect` names what it did not compare
#
# verify-full also runs oracle-drift (scripts/oracle-drift.sh jsonguard): the pinned
# oracle re-derives the committed corpus in a scratch directory and any byte
# difference fails (exit 1); an oracle that cannot run here fails as
# UNVERIFIED (exit 2). Pins: scripts/oracle-pins.env and the lockfiles under
# research/; table in research/ORACLES.md.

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
	@grep -oE '(oracle|detector|strict parser|lossless|robustness|nesting|bytes):.*' $(LOG)

verify-full: verify oracle-drift

oracle-drift:
	@$(ROOT)/scripts/oracle-drift.sh jsonguard
