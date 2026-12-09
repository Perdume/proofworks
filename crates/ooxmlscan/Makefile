# ooxmlscan gate. Run from the repository root as `make verify.ooxmlscan`, or here as
# `make verify`.
#
# verify (quick, no network, no LibreOffice; about 30 s on 4 vCPU from a cold build):
#   hygiene    no_std + alloc, forbid(unsafe_code), no `unsafe` in src/
#   wasm       the library builds for wasm32-unknown-unknown without std
#   test       cargo test --release:
#              - fixtures: 60 files (openpyxl, hand-written parts, LibreOffice round
#                trips, a real LibreOffice pivot table) with 83 planted hiding places:
#                every one found in exactly its place, nothing else reported
#              - clean: cleaned copies are sound (every XML part parses, every
#                relationship resolves, every part has a content type), a re-scan
#                finds nothing the chosen actions cover, visible cells unchanged,
#                cleaning twice changes nothing; masking rewrites every planted marker
#                that can be rewritten
#              - xml: every input of up to 6 symbols over 15 (12.2 million), 30,000
#                mutated real parts: no panic, spans in order; linear time
#              - expat: 50,000 generated documents (a third corrupted) give the same
#                verdict and events as expat (record in tests/data/expat-record.tsv)
#              - robust: 2,700 damaged packages scanned, cleaned and masked, no panic
#
# verify-full (needs python3 + openpyxl 3.1 + Pillow, LibreOffice headless):
#   fixtures   regenerate the fixture set from research/ooxmlscan/gen_fixtures.py into
#              a scratch directory (LibreOffice included) and run the fixture and clean
#              tests on it: catches drift in openpyxl or LibreOffice
#   expat      re-run expat on the corpus: the record still holds, and per-document diff
#   oracle     open every cleaned and masked copy with openpyxl and LibreOffice; for
#              copies that keep hidden cells, the visible values (openpyxl) and the
#              first sheet as CSV (LibreOffice) equal the original's

SHELL := /bin/bash
CARGO ?= cargo
PY ?= python3
ROOT := ../..
R := $(ROOT)/research/ooxmlscan
GATE := /tmp/ooxmlscan-gate
LOG := $(ROOT)/target/ooxmlscan-test.log
SUMMARY := (fixtures:|clean:|mask:|xml |expat differential|robustness|huge ranges)

.PHONY: verify verify-full hygiene wasm test fixtures expat oracle

verify: hygiene wasm test

hygiene:
	@grep -qx '#!\[no_std\]' src/lib.rs || { echo 'ooxmlscan: src/lib.rs is not #![no_std]'; exit 1; }
	@grep -qx '#!\[forbid(unsafe_code)\]' src/lib.rs || { echo 'ooxmlscan: missing #![forbid(unsafe_code)]'; exit 1; }
	@! grep -rnw unsafe src --include=*.rs || { echo 'ooxmlscan: unsafe in src/'; exit 1; }
	@echo 'ooxmlscan: no_std, forbid(unsafe_code), no unsafe blocks'

wasm:
	$(CARGO) build -q -p ooxmlscan --lib --no-default-features --target wasm32-unknown-unknown
	@echo 'ooxmlscan: wasm32-unknown-unknown no_std build ok'

test:
	@mkdir -p $(ROOT)/target
	$(CARGO) test -q --release -p ooxmlscan -- --nocapture --test-threads 4 > $(LOG) 2>&1 || { tail -60 $(LOG); exit 1; }
	@grep -oE '^\.*$(SUMMARY).*' $(LOG) | sed 's/^\.*//'

verify-full: verify fixtures expat oracle

# gen_fixtures.py replaces the --parts directory itself.
fixtures:
	@mkdir -p $(GATE)
	$(PY) $(R)/gen_fixtures.py --xlsx $(GATE)/fixtures-xlsx --parts $(GATE)/fixtures
	OOXMLSCAN_FIXTURES=$(GATE)/fixtures $(CARGO) test -q --release -p ooxmlscan --test fixtures --test clean -- --nocapture > $(GATE)/fixtures.log 2>&1 || { tail -40 $(GATE)/fixtures.log; exit 1; }
	@grep -oE '^\.*(fixtures:|clean:|mask:).*' $(GATE)/fixtures.log | sed 's/^\.*/fresh /'

expat:
	@mkdir -p $(GATE)
	$(CARGO) run -q --release -p ooxmlscan --example xmlcorpus -- 50000 $(GATE)/xml.docs $(GATE)/xml.canon
	$(PY) $(R)/expat_oracle.py --docs $(GATE)/xml.docs --check tests/data/expat-record.tsv
	$(PY) $(R)/expat_oracle.py --docs $(GATE)/xml.docs --diff $(GATE)/xml.canon | tail -1

oracle:
	$(CARGO) build -q --release -p ooxmlscan
	$(PY) -W ignore $(R)/oracle_clean.py --bin $(ROOT)/target/release/ooxmlscan
