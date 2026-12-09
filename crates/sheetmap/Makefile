# sheetmap gate. Run from the repository root as `make verify.sheetmap`, or here as
# `make verify`.
#
# verify (quick, no network; needs only cargo; about 30 s on 4 vCPU from a cold build):
#   hygiene    no_std + alloc, forbid(unsafe_code), no `unsafe` in src/
#              (zero external dependencies is checked by the root Makefile)
#   wasm       the library builds for wasm32-unknown-unknown without std
#   test       cargo test --release:
#              - oracle: phone / zip5 / number / date agree with the second
#                implementation in research/sheetmap/oracle.py on 35,296 sampled
#                cases and, by FNV-1a digest, on 3,997,036 enumerated inputs
#              - orders: generated order sheets (every phone spelling, lost zeros,
#                six date forms, Excel serials, products in one cell, cancelled and
#                duplicated lines) through the three example recipes equal the table
#                computed from the true orders; the only warnings are the values
#                broken on purpose
#              - roundtrip: 20,000 random recipes read back equal, same bytes
#              - robustness: 150,000 mutated recipe texts and 20,000 random recipes
#                on random tables without a panic, deterministic
#              - documented: every step and row step, refusals, explain, CLI
#              - throughput: 100,000 order lines through each example recipe
#
# verify-full (needs python3): oracle drift (re-run oracle.py into
# target/sheetmap-oracle and diff with tests/data) and the generator, round-trip and
# fuzz loops at 50x.

SHELL := /bin/bash
CARGO ?= cargo
ROOT := ../..
R := $(ROOT)/research/sheetmap
LOG := $(ROOT)/target/sheetmap-test.log
DRIFT := $(ROOT)/target/sheetmap-oracle

.PHONY: verify verify-full hygiene wasm test oracle-drift deep

verify: hygiene wasm test

hygiene:
	@grep -qx '#!\[no_std\]' src/lib.rs || { echo 'sheetmap: src/lib.rs is not #![no_std]'; exit 1; }
	@grep -qx '#!\[forbid(unsafe_code)\]' src/lib.rs || { echo 'sheetmap: missing #![forbid(unsafe_code)]'; exit 1; }
	@! grep -rnw unsafe src --include=*.rs || { echo 'sheetmap: unsafe in src/'; exit 1; }
	@echo 'sheetmap: no_std, forbid(unsafe_code), no unsafe blocks'

wasm:
	$(CARGO) build -q -p sheetmap --lib --no-default-features --target wasm32-unknown-unknown
	@echo 'sheetmap: wasm32-unknown-unknown no_std build ok'

test:
	@mkdir -p $(ROOT)/target
	@$(CARGO) test -q --release -p sheetmap -- --nocapture --test-threads 4 > $(LOG) 2>&1 || { tail -60 $(LOG); exit 1; }
	@grep -oE '(oracle|orders|roundtrip|robustness|documented|cli|throughput): .*' $(LOG)
	@echo "sheetmap: $$(grep -c '^test result: ok' $(LOG)) test suites ok"

verify-full: verify oracle-drift deep

oracle-drift:
	@mkdir -p $(DRIFT)
	@python3 -I $(R)/oracle.py $(DRIFT) 2>/dev/null || { echo 'sheetmap: oracle.py failed'; exit 1; }
	@cmp -s $(DRIFT)/oracle-cases.jsonl tests/data/oracle-cases.jsonl \
	  && cmp -s $(DRIFT)/oracle-digests.jsonl tests/data/oracle-digests.jsonl \
	  || { echo 'sheetmap: tests/data drifted from research/sheetmap/oracle.py'; exit 1; }
	@echo 'sheetmap: python oracle re-derived, corpus and digests unchanged'

deep:
	@SHEETMAP_SCALE=50 $(CARGO) test -q --release -p sheetmap --test orders --test recipe_json -- --nocapture 2>&1 \
	  | grep -E '(orders|roundtrip|robustness): |panicked|FAILED' ; test $${PIPESTATUS[0]} -eq 0
