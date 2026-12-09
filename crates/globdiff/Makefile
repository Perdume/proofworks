# globdiff gate. Run from the repository root as `make verify.globdiff`, or here as `make verify`.
#
# verify (quick, no network; about 30 s):
#   hygiene   no_std + alloc, forbid(unsafe_code), no `unsafe` in src/
#   wasm      the library builds for wasm32-unknown-unknown without std
#   test      cargo test --release:
#             - corpus: every dialect gives the answer the real program gave:
#               2,400 random groups (788,037 answers), 1,296 groups from the
#               minimatch/picomatch test files (151,105), the FINDINGS.md cases
#               (1,003); FINDINGS.md's tables are that recorded corpus
#             - github: the gha dialect against 420 workflows recorded on
#               github.com (413 load/refuse answers, 8,195 pushes) and 36,000
#               answers of the Go-regexp model; codeowners against GitHub's
#               syntax check (62 lines); FINDINGS.md's GitHub table
#             - robustness: 20,000 random patterns through every dialect never
#               panic and answer the same when asked twice
#             - cli: the binary's exit codes and error format
#
# verify-full also runs oracle-drift (scripts/oracle-drift.sh globdiff): the
# pinned oracles (npm packages, bash 5.3 + patches, git 2.56.1, PyPI
# editorconfig, CPython 3.11-3.15, Go 1.27.5 with moby/patternmatcher, the
# upstream test-file commits, the stored github.com answers and the Go 1.24
# model of GitHub's filter matcher) re-derive the committed corpus
# in a scratch directory and any byte difference fails (exit 1); an oracle that
# cannot run here fails as UNVERIFIED (exit 2). Pins: scripts/oracle-pins.env
# and the lockfiles and pins.env under research/globdiff; table in
# research/ORACLES.md.

SHELL := /bin/bash
CARGO ?= cargo
ROOT := ../..

.PHONY: verify verify-full hygiene wasm test oracle-drift

verify: hygiene wasm test

hygiene:
	@grep -qx '#!\[no_std\]' src/lib.rs || { echo 'globdiff: src/lib.rs is not #![no_std]'; exit 1; }
	@grep -qx '#!\[forbid(unsafe_code)\]' src/lib.rs || { echo 'globdiff: missing #![forbid(unsafe_code)]'; exit 1; }
	@grep -qx '#!\[forbid(unsafe_code)\]' src/bin/globdiff.rs || { echo 'globdiff: CLI missing #![forbid(unsafe_code)]'; exit 1; }
	@! grep -rnw unsafe src --include=*.rs || { echo 'globdiff: unsafe in src/'; exit 1; }
	@echo 'globdiff: no_std, forbid(unsafe_code), no unsafe blocks'

wasm:
	$(CARGO) build -q -p globdiff --lib --no-default-features --target wasm32-unknown-unknown
	@echo 'globdiff: wasm32-unknown-unknown no_std build ok'

LOG := $(ROOT)/target/globdiff-test.log
test:
	@mkdir -p $(ROOT)/target
	$(CARGO) test -q --release -p globdiff -- --nocapture > $(LOG) 2>&1 || { tail -60 $(LOG); exit 1; }
	@grep -oE '(conformance [a-z]+|robustness|cli|github|github model|codeowners|findings):.*' $(LOG)

verify-full: verify oracle-drift

oracle-drift:
	@$(ROOT)/scripts/oracle-drift.sh globdiff
