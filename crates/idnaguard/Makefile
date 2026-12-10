# idnaguard gates. Run from this directory (the root Makefile does `make -C crates/idnaguard`).
#
#   make verify       quick gate (< 60 s on 4 vCPU): unsafe audit, no_std and wasm32 builds,
#                     tests (IdnaTestV2 19,182 checks with exact status codes, WPT URL IDNA
#                     cases, every code point of IdnaMappingTable.txt and Idna2008.txt,
#                     NormalizationTest NFC, RFC 3492 vectors, long labels against the RFC's
#                     own Punycode steps, ToASCII/ToUnicode fixed point, Python oracle sample,
#                     detector, CLI, linear time on one long label), stress run, speed floor
#   make verify-full  verify + Python differential over 1.35M inputs (every code point),
#                     5M-input stress run, tables and test data regenerated from the pinned
#                     upstream files and diffed (downloads them once into /tmp/idnaguard-data)
#   make oracle       servo/rust-url `idna` differential and speed comparison (crates.io)
#   make survey       the FINDINGS.md numbers: browser vs Python on IdnaTestV2, per code point
#   make tables       regenerate src/tables and tests/data from the pinned sources
SHELL := /bin/bash
CARGO ?= cargo
BIN := ../../target/release/idnaguard
RESEARCH := ../../research/idnaguard
DATA ?= /tmp/idnaguard-data

.PHONY: verify verify-full build unsafe-audit nostd wasm tests conformance stress perf \
        python-oracle tables tables-check oracle survey

verify: unsafe-audit nostd wasm tests conformance stress perf

build:
	$(CARGO) build -q --release -p idnaguard

unsafe-audit:
	@grep -q '^#!\[forbid(unsafe_code)\]' src/lib.rs || { echo "lib.rs must forbid(unsafe_code)"; exit 1; }
	@grep -q '^#!\[no_std\]' src/lib.rs || { echo "lib.rs must be no_std"; exit 1; }
	@if grep -rnE '\bunsafe\b' src --include=*.rs | grep -v 'forbid(unsafe_code)'; then echo "unsafe found"; exit 1; fi
	@echo "unsafe-audit: no unsafe anywhere, forbid(unsafe_code), no_std"

nostd:
	$(CARGO) build -q -p idnaguard --no-default-features --lib

wasm:
	@rustup target list --installed 2>/dev/null | grep -q wasm32-unknown-unknown || rustup target add wasm32-unknown-unknown > /dev/null
	$(CARGO) build -q -p idnaguard --no-default-features --lib --target wasm32-unknown-unknown

tests:
	$(CARGO) test -q --release -p idnaguard

conformance: build
	$(BIN) conformance tests/data/IdnaTestV2.txt

stress: build
	$(BIN) stress 200000

perf: build
	$(BIN) bench --quick --min-rate 1000000

python-oracle: build
	python3 $(RESEARCH)/oracle_python.py $(BIN) tests/data/IdnaTestV2.txt

verify-full: verify python-oracle tables-check
	$(BIN) stress 5000000

# Regenerate the tables and the derived test data from the pinned upstream files.
tables:
	$(RESEARCH)/fetch.sh $(DATA)
	python3 $(RESEARCH)/gen_tables.py $(DATA) src/tables
	python3 $(RESEARCH)/make_test_data.py $(DATA) tests/data

tables-check:
	$(RESEARCH)/fetch.sh $(DATA)
	@rm -rf /tmp/idnaguard-regen && mkdir -p /tmp/idnaguard-regen/tables /tmp/idnaguard-regen/data
	@python3 $(RESEARCH)/gen_tables.py $(DATA) /tmp/idnaguard-regen/tables > /dev/null
	@python3 $(RESEARCH)/make_test_data.py $(DATA) /tmp/idnaguard-regen/data > /dev/null
	@diff -r /tmp/idnaguard-regen/tables src/tables > /dev/null || { echo "tables-check: src/tables differ from a fresh generation"; exit 1; }
	@for f in IdnaTestV2.txt IdnaMappingTable.txt Idna2008.txt NormalizationTest-nfc.txt wpt_IdnaTestV2.tsv; do \
	  cmp -s /tmp/idnaguard-regen/data/$$f tests/data/$$f || { echo "tables-check: tests/data/$$f differs"; exit 1; }; done
	@echo "tables-check: src/tables and tests/data are byte-identical to a fresh generation from the pinned sources"

oracle:
	$(RESEARCH)/oracle/build.sh
	python3 $(RESEARCH)/corpus.py tests/data/IdnaTestV2.txt /tmp/idnaguard-corpus.txt
	/tmp/idnaguard-oracle/target/release/idnaguard-oracle diff /tmp/idnaguard-corpus.txt
	/tmp/idnaguard-oracle/target/release/idnaguard-oracle bench

survey: build
	python3 $(RESEARCH)/parity_python.py $(BIN) tests/data/IdnaTestV2.txt
	python3 $(RESEARCH)/codepoint_survey.py $(BIN)
