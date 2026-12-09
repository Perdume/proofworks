# pseudocheck gate (product bundle: CLI, WebAssembly module, the apps/pseudocheck page).
# Run from the repository root as `make verify.pseudocheck`, or here as `make verify`.
#
# verify (quick, no network; needs python3 with numpy and openpyxl, and node):
#   hygiene    deny(unsafe_code) in lib.rs; `unsafe` only in src/wasm.rs (the
#              exported functions); the bundle depends on workspace crates only
#              (checked by the root Makefile)
#   test       cargo test: the stand-in risk engine's minimal nodes = brute force
#              (k, l, suppression), hierarchies (age, date spellings, region
#              spellings, postcode, occupation, mask); the 300-person fixtures
#              (.xlsx with a title row and date cells, CP949 CSV, numbers
#              already masked) read alike, roles suggested, every operation the
#              page calls, the processed .xlsx read back (every class >= k and
#              l, 처리 내역 counts), the .hwpx/.docx reports through the writers'
#              package checks and read back by doctext, star mode, problems
#   wasm       crates/pseudocheck builds for wasm32-unknown-unknown
#   dist       apps/pseudocheck/build.py --check: both committed pages are what
#              the sources build, the engine did not change since, 1.5 MB budget
#   data       research/pseudocheck/gen.py: the 10,000-person P34 records as
#              .xlsx and CP949 CSV with address spellings and birth dates (1 s)
#   oracle     research/pseudocheck/oracle.py quick: 8 settings of k, l,
#              suppression and column limits, the CLI's minimal nodes = brute
#              force over the lattice from the generator's truth; .xlsx = CSV;
#              --apply read by openpyxl; the reports' counts, no verdict
#   node       apps/pseudocheck/tests/node_wasm.js: the engine inside both
#              committed pages = the CLI (risk, groups, unread values,
#              candidates, .xlsx/.hwpx/.docx bytes) on the fixtures and the
#              10,000-person files
#
# verify-full (also needs require('playwright') with Chromium, and LibreOffice):
#   oracle-full  54 settings (k 2/5/10 x l -/2/3 x suppression 0/1/5% x limits)
#   e2e        apps/pseudocheck/tests/e2e.js, both pages from file://: the
#              10,000-person .xlsx and CP949 CSV, roles, risk, candidate table =
#              CLI, downloads = CLI bytes, broken file, Web Worker, 0 network
#              requests, 0 console errors (LANG=C.UTF-8)
#   office     research/pseudocheck/office.py: LibreOffice reads the page's
#              .xlsx and .docx (rows, no identifier column, 처리 내역 numbers)

SHELL := /bin/bash
CARGO ?= cargo
ROOT := ../..
APP := $(ROOT)/apps/pseudocheck
R := $(ROOT)/research/pseudocheck
T := $(ROOT)/target/pseudocheck-gate
BIN := $(ROOT)/target/release/pseudocheck
WASM := $(ROOT)/target/wasm32-unknown-unknown/release/pseudocheck.wasm
LOG := $(ROOT)/target/pseudocheck-test.log
# the generator and the oracle need numpy and openpyxl; without them (a bare CI
# runner) those steps are skipped with a note and the Node check runs on the
# committed fixtures only
PYOK := $(shell python3 -c 'import numpy, openpyxl' 2>/dev/null && echo yes)

.PHONY: verify verify-full hygiene test wasm dist data oracle node oracle-full e2e office bin

verify: hygiene test wasm dist oracle node

hygiene:
	@grep -qx '#!\[deny(unsafe_code)\]' src/lib.rs || { echo 'pseudocheck: src/lib.rs lacks #![deny(unsafe_code)]'; exit 1; }
	@test "$$(grep -rlw unsafe src --include=*.rs)" = "src/wasm.rs" || { echo 'pseudocheck: unsafe outside src/wasm.rs'; exit 1; }
	@echo 'pseudocheck: deny(unsafe_code), unsafe only in the wasm exports'

test:
	@mkdir -p $(ROOT)/target
	@$(CARGO) test -q --release -p pseudocheck -- --nocapture --test-threads=1 > $(LOG) 2>&1 || { tail -60 $(LOG); exit 1; }
	@grep -oE 'pseudocheck [a-z]+: .*' $(LOG)
	@echo "pseudocheck: cargo test ok ($$(grep -c '^test result: ok' $(LOG)) suites)"

wasm:
	$(CARGO) build -q --release -p pseudocheck --lib --target wasm32-unknown-unknown
	@echo "pseudocheck: wasm32 build ok ($$(wc -c < $(WASM)) bytes before stripping)"

dist: wasm
	@python3 -I $(APP)/build.py --check

bin:
	$(CARGO) build -q --release -p pseudocheck --bin pseudocheck

$(T)/truth.json: $(R)/gen.py
	@mkdir -p $(T)
	@python3 -I $(R)/gen.py $(T) 10000
	@echo 'pseudocheck: 10,000-person P34 records written (.xlsx, CP949 CSV, truth)'

ifeq ($(PYOK),yes)
data: $(T)/truth.json

oracle: bin data
	@python3 -I $(R)/oracle.py $(BIN) $(T) quick

node: bin data
	@node $(APP)/tests/node_wasm.js $(BIN) $(T)
else
data:
	@echo 'pseudocheck: numpy or openpyxl missing: 10,000-person records and oracle skipped'

oracle: data

node: bin
	@node $(APP)/tests/node_wasm.js $(BIN)
endif

verify-full: verify oracle-full e2e office

oracle-full: bin data
	@python3 -I $(R)/oracle.py $(BIN) $(T) full

e2e: bin data
	@mkdir -p $(T)/page
	@LANG=C.UTF-8 PSEUDOCHECK_KEEP=$(T)/page node $(APP)/tests/e2e.js $(BIN) $(T)

office: e2e
	@python3 -I $(R)/office.py $(T)/page; s=$$?; \
	if [ $$s -eq 77 ]; then echo 'pseudocheck: office check skipped (LibreOffice missing)'; elif [ $$s -ne 0 ]; then exit $$s; fi
