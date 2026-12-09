# textmeasure gates. Run from this directory (the root Makefile does `make -C crates/textmeasure`).
#
#   make verify       quick gate (< 60 s on 4 vCPU): unsafe audit, no_std and wasm32 builds,
#                     tests (GraphemeBreakTest 766 cases, Intl.Segmenter on 15,000 strings,
#                     Python wcwidth on every code point in 10 contexts and on 15,000 strings,
#                     properties, CLI), conformance and selftest through the binary, speed floor
#   make verify-full  verify + tables regenerated from the pinned Unicode 17.0 files and diffed
#                     + live differential: 3 x 200,000 fresh strings through Node Intl.Segmenter
#                     (ICU 78) and Python wcwidth 0.8.3 (PyPI)
#                     + platforms-live: 2 x 20,000 fresh strings through twitter-text 3.1.0, two
#                     SMS calculators (npm, package-lock) and CPython's cp949/euc_kr codecs
#   make tables       regenerate src/tables.rs and tests/data/GraphemeBreakTest.txt
#   make x-tables     regenerate src/x_tables.rs from twitter-text (npm ci, package-lock)
#   make db-oracle    tests/data/db_*.txt: insert every case into MySQL, PostgreSQL, SQL Server and
#                     Oracle (Docker, images pinned by digest in research/textmeasure/platforms/db)
#   make survey       FINDINGS.md numbers: glibc wcwidth(3) against wcwidth 0.8.3, every code point
#
# The recorded oracle corpora in tests/data are re-derived by `make oracle-drift.textmeasure`
# from the repository root (scripts/oracle-drift.sh).
SHELL := /bin/bash
CARGO ?= cargo
BIN := ../../target/release/textmeasure
RESEARCH := ../../research/textmeasure
DATA ?= /tmp/textmeasure-data

.PHONY: verify verify-full build unsafe-audit nostd wasm tests conformance selftest perf \
        tables tables-check live survey platforms-live x-tables db-oracle

verify: unsafe-audit nostd wasm tests conformance selftest perf

build:
	$(CARGO) build -q --release -p textmeasure

unsafe-audit:
	@grep -q '^#!\[forbid(unsafe_code)\]' src/lib.rs || { echo "lib.rs must forbid(unsafe_code)"; exit 1; }
	@grep -q '^#!\[no_std\]' src/lib.rs || { echo "lib.rs must be no_std"; exit 1; }
	@if grep -rnE '\bunsafe\b' src --include=*.rs | grep -v 'forbid(unsafe_code)'; then echo "unsafe found"; exit 1; fi
	@echo "unsafe-audit: no unsafe anywhere, forbid(unsafe_code), no_std"

nostd:
	$(CARGO) build -q -p textmeasure --no-default-features --lib

wasm:
	@rustup target list --installed 2>/dev/null | grep -q wasm32-unknown-unknown || rustup target add wasm32-unknown-unknown > /dev/null
	$(CARGO) build -q -p textmeasure --no-default-features --lib --target wasm32-unknown-unknown

tests:
	$(CARGO) test -q --release -p textmeasure

conformance: build
	$(BIN) conformance tests/data/GraphemeBreakTest.txt

selftest: build
	$(BIN) selftest tests/data/corpus.txt tests/data/icu_graphemes.txt tests/data/wcwidth_strings.txt

perf: build
	$(BIN) bench --quick --min-rate 20

verify-full: verify tables-check live platforms-live

live: build
	$(RESEARCH)/oracle/live.sh $(BIN) 200000 101 202 303

platforms-live:
	$(RESEARCH)/platforms/live.sh 20000 131 232

x-tables:
	cd $(RESEARCH)/platforms && npm ci --ignore-scripts --no-audit --no-fund --loglevel=error
	cd $(RESEARCH)/platforms && node gen_x_tables.js $(CURDIR)/src/x_tables.rs

db-oracle:
	$(RESEARCH)/platforms/db/run.sh $(CURDIR)/tests/data

tables:
	$(RESEARCH)/fetch.sh $(DATA)
	python3 $(RESEARCH)/gen_tables.py $(DATA) src/tables.rs
	cp $(DATA)/GraphemeBreakTest.txt tests/data/GraphemeBreakTest.txt

tables-check:
	$(RESEARCH)/fetch.sh $(DATA)
	@python3 $(RESEARCH)/gen_tables.py $(DATA) /tmp/textmeasure-tables.rs > /dev/null
	@cmp -s /tmp/textmeasure-tables.rs src/tables.rs || { echo "tables-check: src/tables.rs differs from a fresh generation"; exit 1; }
	@cmp -s $(DATA)/GraphemeBreakTest.txt tests/data/GraphemeBreakTest.txt || { echo "tables-check: tests/data/GraphemeBreakTest.txt differs"; exit 1; }
	@echo "tables-check: src/tables.rs and GraphemeBreakTest.txt are byte-identical to a fresh generation from the pinned Unicode 17.0 files"

survey:
	$(RESEARCH)/fetch.sh $(DATA)
	gcc -O2 -o /tmp/textmeasure-glibc-wcwidth $(RESEARCH)/oracle/glibc_wcwidth.c
	/tmp/textmeasure-glibc-wcwidth > /tmp/textmeasure-glibc.txt
	python3 -I $(RESEARCH)/oracle/compare_glibc.py /tmp/textmeasure-glibc.txt tests/data/wcwidth_codepoints.txt $(DATA)
