# cfbkit gate. Run from the repository root as `make verify.cfbkit`, or here as
# `make verify`.
#
# verify (quick, no network, no LibreOffice; about 15 s on 4 vCPU from a cold build):
#   hygiene    no_std + alloc, forbid(unsafe_code), no `unsafe` in src/
#              (zero external dependencies is checked by the root Makefile)
#   wasm       the library builds for wasm32-unknown-unknown without std
#   test       cargo test --release:
#              - fixtures: files made by LibreOffice 24.2 (.xls, .doc with only small
#                streams, password-protected .xlsx) and by an independent Python writer
#                (research/cfbkit/pycfb.py, version 3 and 4, nested and empty storages)
#                list the paths, sizes and SHA-256 that LibreOffice's own reader recorded
#                (tests/data/expected.tsv); read -> write -> read keeps the map and the
#                root class id, and rewriting a rewrite gives the same bytes
#              - write: small streams only, large only, the 4095/4096 cutoff, nesting
#                8 deep, 1000 siblings, the DIFAT line (13,842 data sectors fit in 109
#                FAT sectors, 13,843 need a DIFAT sector), 16 MB; every storage's tree
#                checked by an independent parser (sorted, red-black); output does not
#                depend on input order; SHA-256 of three outputs pinned
#              - corrupt: loops, out-of-range sectors, overlapping chains and false sizes
#                in streams, mini streams, the mini FAT, the DIFAT and the directory;
#                tree loops, bad names, duplicates; one damaged stream leaves the rest
#                readable
#              - robustness: 20,000 mutated and 5,000 random files without a panic;
#                30,000 streams and a 30,000-long sibling chain in linear time
#              - cli
#
# verify-full (needs network, python3 with `import uno` (LibreOffice), openpyxl and
# cryptography, all already in this environment): research/cfbkit/gate.py, 105 checks
# that LibreOffice reads what cfbkit writes and cfbkit reads what others write
# (research/cfbkit/README.md), then 500,000 fuzz cases.

SHELL := /bin/bash
CARGO ?= cargo
ROOT := ../..
R := $(ROOT)/research/cfbkit
LOG := $(ROOT)/target/cfbkit-test.log
FX ?= $(ROOT)/target/cfbkit-fixtures

.PHONY: verify verify-full hygiene wasm test oracle deep

verify: hygiene wasm test

hygiene:
	@grep -qx '#!\[no_std\]' src/lib.rs || { echo 'cfbkit: src/lib.rs is not #![no_std]'; exit 1; }
	@grep -qx '#!\[forbid(unsafe_code)\]' src/lib.rs || { echo 'cfbkit: missing #![forbid(unsafe_code)]'; exit 1; }
	@! grep -rnw unsafe src --include=*.rs || { echo 'cfbkit: unsafe in src/'; exit 1; }
	@echo 'cfbkit: no_std, forbid(unsafe_code), no unsafe blocks'

wasm:
	$(CARGO) build -q -p cfbkit --lib --no-default-features --target wasm32-unknown-unknown
	@echo 'cfbkit: wasm32-unknown-unknown no_std build ok'

test:
	@mkdir -p $(ROOT)/target
	$(CARGO) test -q --release -p cfbkit -- --nocapture --test-threads 4 > $(LOG) 2>&1 || { tail -60 $(LOG); exit 1; }
	@grep -oE '(fixtures|layouts|difat|deterministic|refusals|corrupt|robustness|linear time|cli): .*' $(LOG)

verify-full: verify oracle deep

oracle:
	$(CARGO) build -q --release -p cfbkit
	@sh $(R)/fetch_samples.sh $(FX)/samples
	@rm -rf $(FX)/work
	@python3 -I $(R)/gate.py $(ROOT)/target/release/cfbkit $(FX)/samples $(FX)/work

deep:
	CFBKIT_FUZZ=500000 $(CARGO) test -q --release -p cfbkit --test robustness -- --nocapture 2>&1 | grep -E 'robustness:|panicked'
