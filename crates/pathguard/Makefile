# pathguard gate. Run from the repository root as `make verify.pathguard`,
# or here as `make verify`.
#
# verify (quick, no network; about 25 s with the build):
#   hygiene   no_std + alloc, forbid(unsafe_code), no `unsafe` in src/
#   wasm      the library builds for wasm32-unknown-unknown without std
#   test      cargo test --release:
#             - oracle: 50 API columns (Python posixpath / ntpath / pathlib,
#               Node path.posix / path.win32, Go filepath for linux and for
#               windows from the toolchain's own source, Java Path, Rust
#               std::path, four percent-decoders) == the recorded outputs of
#               CPython 3.13, Node 22, Go 1.24, Java 21 and rustc on 5,931
#               inputs, every string of up to 3 tokens included
#             - replay: all 34 checks == the checks' own code run in Python,
#               Node, Go, Java and Rust on 1,860 inputs (25k outcomes),
#               including every witness the search reports
#             - search: the 16 checks catalogued as failing have an escaping
#               input, the 18 catalogued as holding have none among all inputs
#               of up to 6 tokens (POSIX) / 5 tokens (Windows)
#             - land: the Windows path forms Microsoft documents, POSIX rules
#             - robustness: 40k random (base, input) pairs, no panic
#             - cli: --help / --version / exit codes / JSON
#
# verify-full also searches one token deeper (7 POSIX, 6 Windows: up to 1M
# inputs per POSIX check and 2M per Windows check, 45 s) and runs oracle-drift
# (scripts/oracle-drift.sh pathguard): the pinned runtimes re-derive every
# recorded file in a scratch directory and any byte difference fails.

SHELL := /bin/bash
CARGO ?= cargo
ROOT := ../..

.PHONY: verify verify-full hygiene wasm test deep oracle-drift

verify: hygiene wasm test

hygiene:
	@grep -qx '#!\[no_std\]' src/lib.rs || { echo 'pathguard: src/lib.rs is not #![no_std]'; exit 1; }
	@grep -qx '#!\[forbid(unsafe_code)\]' src/lib.rs || { echo 'pathguard: missing #![forbid(unsafe_code)]'; exit 1; }
	@! grep -rnw unsafe src --include=*.rs || { echo 'pathguard: unsafe in src/'; exit 1; }
	@echo 'pathguard: no_std, forbid(unsafe_code), no unsafe blocks'

wasm:
	$(CARGO) build -q -p pathguard --lib --no-default-features --target wasm32-unknown-unknown
	@echo 'pathguard: wasm32-unknown-unknown no_std build ok'

LOG := $(ROOT)/target/pathguard-test.log
test:
	@mkdir -p $(ROOT)/target
	$(CARGO) test -q --release -p pathguard -- --nocapture > $(LOG) 2>&1 || { tail -60 $(LOG); exit 1; }
	@grep -oE '(oracle|replay|search|witnesses|land|robustness): .*' $(LOG)

deep:
	$(CARGO) test -q --release -p pathguard --test idioms -- --ignored --nocapture > $(ROOT)/target/pathguard-deep.log 2>&1 || { tail -40 $(ROOT)/target/pathguard-deep.log; exit 1; }
	@grep -oE 'deep search: .*' $(ROOT)/target/pathguard-deep.log

verify-full: verify deep oracle-drift

oracle-drift:
	@$(ROOT)/scripts/oracle-drift.sh pathguard
