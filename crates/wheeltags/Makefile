# wheeltags gate. Run from the repository root as `make verify.wheeltags`, or here as `make verify`.
#
# verify (quick, no network; a few seconds):
#   hygiene   no_std + alloc, forbid(unsafe_code), no `unsafe` in src/
#   wasm      the library builds for wasm32-unknown-unknown without std
#   test      cargo test --release:
#             - oracle (tests/data, research/wheeltags/gen.py): 5,483 wheel
#               file names parse as packaging 26.3 parse_wheel_filename;
#               1,472 versions normalize and order as packaging; 373 machine
#               platform lists, 525 native tag lists (225,141 tags) and 322
#               pip --platform tag lists (79,494 tags) are identical, in
#               order; 2,336 real PyPI tag strings x 34 environments get
#               pip's priority, and every rejection on a real machine has a
#               specific reason; 38 `pip install --dry-run` runs pick the
#               wheel select() picks
#             - robustness: 200k random inputs never panic or run away
#             - cli: --help/--version/usage errors (GAPS.md G5), exit codes,
#               --json, names from standard input
#
# verify-full also runs oracle-drift (scripts/oracle-drift.sh wheeltags): pip 26.3
# and packaging 26.3 (research/wheeltags/requirements.txt) re-derive tests/data and
# src/unicode.rs in a scratch directory and any byte difference fails (exit 1);
# an oracle that cannot run here fails as UNVERIFIED (exit 2).

SHELL := /bin/bash
CARGO ?= cargo
ROOT := ../..

.PHONY: verify verify-full hygiene wasm test oracle-drift

verify: hygiene wasm test

hygiene:
	@grep -qx '#!\[no_std\]' src/lib.rs || { echo 'wheeltags: src/lib.rs is not #![no_std]'; exit 1; }
	@grep -qx '#!\[forbid(unsafe_code)\]' src/lib.rs || { echo 'wheeltags: missing #![forbid(unsafe_code)]'; exit 1; }
	@! grep -rnw unsafe src --include=*.rs || { echo 'wheeltags: unsafe in src/'; exit 1; }
	@echo 'wheeltags: no_std, forbid(unsafe_code), no unsafe blocks'

wasm:
	$(CARGO) build -q -p wheeltags --lib --no-default-features --target wasm32-unknown-unknown
	@echo 'wheeltags: wasm32-unknown-unknown no_std build ok'

LOG := $(ROOT)/target/wheeltags-test.log
test:
	@mkdir -p $(ROOT)/target
	$(CARGO) test -q --release -p wheeltags -- --nocapture --test-threads=1 > $(LOG) 2>&1 || { tail -60 $(LOG); exit 1; }
	@grep -oE '(oracle|robustness):.*' $(LOG)

verify-full: verify oracle-drift

oracle-drift:
	@$(ROOT)/scripts/oracle-drift.sh wheeltags
