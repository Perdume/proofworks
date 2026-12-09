# surveyreport gate (product bundle: CLI, WebAssembly module, the apps/surveyreport page).
# Run from the repository root as `make verify.surveyreport`, or here as `make verify`.
#
# verify (quick, no network; needs python3 with pandas and openpyxl, and node):
#   hygiene    deny(unsafe_code) in lib.rs; `unsafe` only in src/wasm.rs (the
#              exported functions); the bundle depends on workspace crates only
#              (checked by the root Makefile)
#   test       cargo test on the 300-person fixtures (UTF-8 BOM CSV, CP949 CSV,
#              .xlsx with date cells, .xlsx with a title row): the three shapes
#              read alike; kinds, checkbox options with commas, 이름·연락처 left
#              out; counts = an independent recount; '응답 적음' and hiding;
#              pasted options, forced kinds, reversed scales; the .hwpx/.docx
#              reports through the writers' package checks and read back by
#              doctext with the ten phone numbers masked; the .xlsx read back;
#              half-up rounding; problems in words (.xls, broken files)
#   wasm       crates/surveyreport builds for wasm32-unknown-unknown
#   dist       apps/surveyreport/build.py --check: both committed pages are what
#              the sources build, the engine did not change since, 1.5 MB budget
#   data       research/surveyreport/gen.py: three P30-style surveys (12
#              questions, 300 respondents) as UTF-8 CSV, CP949 CSV and .xlsx (1 s)
#   oracle     research/surveyreport/oracle.py: pandas and openpyxl against the
#              CLI on 3 surveys × 3 shapes: kinds, options, counts, percentages,
#              means, cross tables by 학년; the .xlsx reports read back; every
#              report has the titles and no unmasked phone number
#   node       apps/surveyreport/tests/node_wasm.js: the engine inside both
#              committed pages = the CLI (columns, analysis, .hwpx/.docx/.xlsx
#              bytes) on the fixtures and the 9 generated files
#
# verify-full (also needs require('playwright') with Chromium, and LibreOffice):
#   e2e        apps/surveyreport/tests/e2e.js, both pages from file://: 3 surveys
#              × 3 shapes, kinds = CLI, 학년 picked, downloads = CLI bytes, pasted
#              options, '응답 적음', .xls and broken files, Web Worker, 0 network
#              requests, 0 console errors (LANG=C.UTF-8)
#   office     research/surveyreport/office.py: LibreOffice reads the page's
#              .docx (→ PDF → pdftotext) and .xlsx (every sheet → CSV): titles,
#              table rows and cross tables = the analysis, no phone number

SHELL := /bin/bash
CARGO ?= cargo
ROOT := ../..
APP := $(ROOT)/apps/surveyreport
R := $(ROOT)/research/surveyreport
T := $(ROOT)/target/surveyreport-gate
BIN := $(ROOT)/target/release/surveyreport
WASM := $(ROOT)/target/wasm32-unknown-unknown/release/surveyreport.wasm
LOG := $(ROOT)/target/surveyreport-test.log
# the generator and the oracle need pandas and openpyxl; without them (a bare CI
# runner) those steps are skipped with a note and the Node check runs on the
# committed fixtures only
PYOK := $(shell python3 -c 'import pandas, openpyxl' 2>/dev/null && echo yes)

.PHONY: verify verify-full hygiene test wasm dist data oracle node e2e office bin

verify: hygiene test wasm dist oracle node

hygiene:
	@grep -qx '#!\[deny(unsafe_code)\]' src/lib.rs || { echo 'surveyreport: src/lib.rs lacks #![deny(unsafe_code)]'; exit 1; }
	@test "$$(grep -rlw unsafe src --include=*.rs)" = "src/wasm.rs" || { echo 'surveyreport: unsafe outside src/wasm.rs'; exit 1; }
	@echo 'surveyreport: deny(unsafe_code), unsafe only in the wasm exports'

test:
	@mkdir -p $(ROOT)/target
	@$(CARGO) test -q --release -p surveyreport -- --nocapture --test-threads=1 > $(LOG) 2>&1 || { tail -60 $(LOG); exit 1; }
	@grep -oE 'surveyreport [a-z ]+: .*' $(LOG)
	@echo "surveyreport: cargo test ok ($$(grep -c '^test result: ok' $(LOG)) suites)"

wasm:
	$(CARGO) build -q --release -p surveyreport --lib --target wasm32-unknown-unknown
	@echo "surveyreport: wasm32 build ok ($$(wc -c < $(WASM)) bytes before stripping)"

dist: wasm
	@python3 -I $(APP)/build.py --check

bin:
	$(CARGO) build -q --release -p surveyreport --bin surveyreport

$(T)/truth.json: $(R)/gen.py
	@mkdir -p $(T)
	@python3 -I $(R)/gen.py $(T) 300
	@echo 'surveyreport: three 300-person surveys written (UTF-8 CSV, CP949 CSV, .xlsx, truth)'

ifeq ($(PYOK),yes)
data: $(T)/truth.json

oracle: bin data
	@python3 -I $(R)/oracle.py $(BIN) $(T)

node: bin data
	@node $(APP)/tests/node_wasm.js $(BIN) $(T)
else
data:
	@echo 'surveyreport: pandas or openpyxl missing: generated surveys and oracle skipped'

oracle: data

node: bin
	@node $(APP)/tests/node_wasm.js $(BIN)
endif

verify-full: verify e2e office

e2e: bin data
	@mkdir -p $(T)/page
	@LANG=C.UTF-8 SURVEYREPORT_KEEP=$(T)/page node $(APP)/tests/e2e.js $(BIN) $(T)

office: e2e
	@python3 -I $(R)/office.py $(T)/page; s=$$?; \
	if [ $$s -eq 77 ]; then echo 'surveyreport: office check skipped (LibreOffice missing)'; elif [ $$s -ne 0 ]; then exit $$s; fi
