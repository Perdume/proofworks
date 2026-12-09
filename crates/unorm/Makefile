# unorm gates. Run from the repository root as `make verify.unorm`, or here
# as `make verify`.
#
# verify (quick, no network; about 20 s on 4 vCPU after the build):
#   hygiene      no_std + alloc, forbid(unsafe_code), no `unsafe` in src/
#                (zero external dependencies is checked by the root Makefile)
#   nostd, wasm  the library builds without std, and for wasm32-unknown-unknown
#   test         cargo test --release:
#                - conformance: every line of NormalizationTest.txt 18.0.0
#                  (20,171 lines; the 17.0.0 file is a subset), all four forms,
#                  plus every code point the file does not list, plus the
#                  library invariants on every column
#                - oracle: Node String.prototype.normalize (ICU, Unicode 17.0)
#                  and CPython unicodedata (15.1) on 24,592 recorded inputs;
#                  exact agreement wherever the oracle knows every code point
#                - cli, unit tests, doc tests
#   conformance  the same file through the CLI
#   stress       200,000 random strings: idempotence, NFC(NFD(x)) = NFC(x)
#                and the other form identities, quick check / is_normalized /
#                explain / chunks agree with normalize
#   perf         throughput floor (slowest form and input >= 40 MB/s)
#
# verify-full (network the first time: unicode.org, for the pinned UCD files):
#   tables-check src/tables.rs, tests/data/NormalizationTest.txt and the
#                oracle inputs regenerate byte for byte from the pinned,
#                sha256-checked UCD 18.0.0 files
#   official-17  the original NormalizationTest-17.0.0.txt and 18.0.0 files
#                (with comments) through the CLI
#   live         every code point and 200,000 random strings, all four forms,
#                against Node (ICU) and CPython live
#   stress-big   5,000,000 random strings
#
# make ecosystem  unicode-normalization 0.1.26 and ICU4X icu_normalizer 2.4.0
#                 (crates.io, both Unicode 18.0.0): every code point and every
#                 oracle input, quick check on chained composites, speed
# make tables     regenerate src/tables.rs and tests/data from the pinned sources
# make oracle-drift.unorm (from the root) re-records the Node and Python answers
SHELL := /bin/bash
CARGO ?= cargo
PY ?= python3
ROOT := ../..
R := $(ROOT)/research/unorm
BIN := $(ROOT)/target/release/unorm
DATA ?= /tmp/unorm-data
REGEN := $(ROOT)/target/unorm-regen

.PHONY: verify verify-full hygiene nostd wasm build test conformance stress perf \
        tables tables-check official-17 live stress-big ecosystem

verify: hygiene nostd wasm test conformance stress perf

hygiene:
	@grep -qx '#!\[no_std\]' src/lib.rs || { echo 'unorm: src/lib.rs is not #![no_std]'; exit 1; }
	@grep -qx '#!\[forbid(unsafe_code)\]' src/lib.rs || { echo 'unorm: missing #![forbid(unsafe_code)]'; exit 1; }
	@! grep -rnw unsafe src --include=*.rs | grep -v 'forbid(unsafe_code)' || { echo 'unorm: unsafe in src/'; exit 1; }
	@echo 'unorm: no_std, forbid(unsafe_code), no unsafe blocks'

nostd:
	$(CARGO) build -q -p unorm --lib --no-default-features

wasm:
	@rustup target list --installed 2>/dev/null | grep -q wasm32-unknown-unknown || rustup target add wasm32-unknown-unknown > /dev/null
	$(CARGO) build -q -p unorm --lib --no-default-features --target wasm32-unknown-unknown
	@echo 'unorm: wasm32-unknown-unknown no_std build ok'

build:
	$(CARGO) build -q --release -p unorm

LOG := $(ROOT)/target/unorm-test.log
test:
	@mkdir -p $(ROOT)/target
	$(CARGO) test -q --release -p unorm -- --nocapture > $(LOG) 2>&1 || { tail -60 $(LOG); exit 1; }
	@grep -hoE '(NormalizationTest 18|Node/ICU|CPython unicodedata).*' $(LOG) | sort -u
	@echo "unorm: $$(grep -oE '^test result: ok\. [0-9]+ passed' $(LOG) | awk '{s+=$$4} END {print s}') tests passed"

conformance: build
	$(BIN) conformance tests/data/NormalizationTest.txt

stress: build
	$(BIN) stress 200000

perf: build
	$(BIN) bench --quick --min-rate 40 | tail -1

verify-full: verify tables-check official-17 live stress-big

tables:
	$(R)/fetch.sh $(DATA)
	$(PY) -I $(R)/gen_tables.py $(DATA) src/tables.rs
	$(PY) -I $(R)/make_test_data.py $(DATA) tests/data
	$(PY) -I $(R)/oracle/cases.py $(DATA) > tests/data/oracle-cases.txt

tables-check:
	$(R)/fetch.sh $(DATA)
	@mkdir -p $(REGEN)
	@$(PY) -I $(R)/gen_tables.py $(DATA) $(REGEN)/tables.rs
	@$(PY) -I $(R)/make_test_data.py $(DATA) $(REGEN) > /dev/null
	@$(PY) -I $(R)/oracle/cases.py $(DATA) > $(REGEN)/oracle-cases.txt
	@cmp -s $(REGEN)/tables.rs src/tables.rs || { echo 'tables-check: src/tables.rs differs from a fresh generation'; exit 1; }
	@cmp -s $(REGEN)/NormalizationTest.txt tests/data/NormalizationTest.txt || { echo 'tables-check: tests/data/NormalizationTest.txt differs'; exit 1; }
	@cmp -s $(REGEN)/oracle-cases.txt tests/data/oracle-cases.txt || { echo 'tables-check: tests/data/oracle-cases.txt differs'; exit 1; }
	@echo 'tables-check: src/tables.rs and tests/data are byte-identical to a fresh generation from the pinned UCD 18.0.0 files'

official-17: build
	$(R)/fetch.sh $(DATA) > /dev/null
	$(BIN) conformance $(DATA)/NormalizationTest-17.0.0.txt
	$(BIN) conformance $(DATA)/NormalizationTest.txt

live: build
	$(PY) -I $(R)/oracle/live.py $(BIN) 200000

stress-big: build
	$(BIN) stress 5000000

ecosystem:
	$(R)/oracle/rust/build.sh
	/tmp/unorm-oracle/target/release/unorm-oracle qc
	/tmp/unorm-oracle/target/release/unorm-oracle diff tests/data/oracle-cases.txt
	/tmp/unorm-oracle/target/release/unorm-oracle diff all
	/tmp/unorm-oracle/target/release/unorm-oracle bench
