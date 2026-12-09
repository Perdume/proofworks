# mdparse gates. Run from the repository root as `make verify.mdparse`, or here as `make verify`.
#
#   make verify       quick gate (no network):
#     hygiene         no_std, forbid(unsafe_code), no `unsafe` in src/
#                     (zero external dependencies is checked by the root Makefile)
#     nostd, wasm     the library builds without std, and for wasm32-unknown-unknown
#     test            cargo test --release, every count pinned:
#                     - spec: CommonMark 0.31.2 spec.json 652/652, GFM spec.txt 672/672,
#                       cmark-gfm extensions.txt 30/30 and regression.txt 26/26, byte for byte
#                     - ai: emphasis next to CJK text equal to markdown-it 15.0.3 with and
#                       without markdown-it-cjk-friendly 3.0.0 on 4,028 recorded cases; math,
#                       footnotes, safe HTML, tables with <br>, document model, runs
#                     - oracle: commonmark.js 0.31.2 on 5,000 recorded random documents
#                       (4,990 identical, 10 differ only by a tab before a soft break)
#                     - pathological: cmark's and cmark-gfm's pathological_tests.py plus the
#                       extensions, time per input byte flat at 4x the input;
#                       100,000-deep nesting parses, renders and drops
#                     - fuzz: 470,000 random and mutated inputs without panic, tree invariants
#                     - cli
#   make verify-full  verify + the oracles re-run from their pinned sources (network):
#                     sources-check  spec files re-downloaded (sha256-pinned) = tests/data
#                     tables-check   src/tables regenerated from Unicode 17 / WHATWG / CJK
#                                    ranges = committed, byte for byte
#                     oracle-check   `npm ci` of research/mdparse/oracle (exact lockfile),
#                                    both oracle corpora regenerated = tests/data, byte for byte
#   make tables       regenerate src/tables from the pinned sources
#   make oracles      regenerate tests/data/{cjk,commonmark}-oracle.json (Node 22, npm)
SHELL := /bin/bash
CARGO ?= cargo
PY ?= python3
NODE ?= node
NPM ?= npm
ROOT := ../..
R := $(ROOT)/research/mdparse
DATA ?= /tmp/mdparse-data
# npm ci replaces node_modules here on every run.
NODEDIR := $(ROOT)/target/mdparse-oracle
LOG := $(ROOT)/target/mdparse-test.log
ORACLES := cjk-oracle.json commonmark-oracle.json

.PHONY: verify verify-full hygiene nostd wasm test sources-check tables tables-check oracle-env oracle-check oracles

verify: hygiene nostd wasm test

hygiene:
	@grep -qx '#!\[no_std\]' src/lib.rs || { echo 'mdparse: src/lib.rs is not #![no_std]'; exit 1; }
	@grep -qx '#!\[forbid(unsafe_code)\]' src/lib.rs || { echo 'mdparse: missing #![forbid(unsafe_code)]'; exit 1; }
	@if grep -rnwE 'unsafe' src --include=*.rs | grep -v 'forbid(unsafe_code)'; then echo 'mdparse: unsafe in src/'; exit 1; fi
	@echo 'mdparse: no_std, forbid(unsafe_code), no unsafe blocks'

nostd:
	$(CARGO) build -q -p mdparse --lib --no-default-features

wasm:
	$(CARGO) build -q -p mdparse --lib --no-default-features --target wasm32-unknown-unknown
	@echo 'mdparse: wasm32-unknown-unknown no_std build ok'

test:
	@mkdir -p $(ROOT)/target
	$(CARGO) test -q --release -p mdparse -- --nocapture --test-threads 4 > $(LOG) 2>&1 || { tail -60 $(LOG); exit 1; }
	@grep -oE '^\.*(spec|ai|oracle|fuzz):.*' $(LOG) | sed 's/^\.*//' | sort
	@n=$$(grep -cE '^\.*pathological:' $(LOG)); echo "pathological: $$n cases, time per input byte flat at 4x the input; 100,000-deep nesting ok"
	@grep -E '^test result' $(LOG) | awk '{p+=$$4; f+=$$6} END {print "mdparse: " p " tests passed, " f " failed"}'

verify-full: verify sources-check tables-check oracle-check

sources-check:
	$(R)/fetch.sh $(DATA)
	@for f in commonmark-spec-0.31.2.json gfm-spec.txt gfm-extensions.txt gfm-regression.txt; do \
	  cmp -s $(DATA)/$$f tests/data/$$f || { echo "sources-check: tests/data/$$f differs from the pinned source"; exit 1; }; done
	@echo 'sources-check: the four conformance files in tests/data are the pinned upstream files'

tables:
	$(R)/fetch.sh $(DATA)
	$(PY) $(R)/gen_tables.py $(DATA) src/tables

tables-check:
	$(R)/fetch.sh $(DATA) > /dev/null
	@out=$$(mktemp -d); $(PY) $(R)/gen_tables.py $(DATA) $$out > /dev/null; \
	for f in punct.rs casefold.rs entities.rs cjk.rs; do \
	  cmp -s $$out/$$f src/tables/$$f || { echo "tables-check: src/tables/$$f differs"; exit 1; }; done
	@echo 'tables-check: src/tables is byte-identical to a fresh generation from the pinned sources'

oracle-env:
	@mkdir -p $(NODEDIR)
	@cp $(R)/oracle/package.json $(R)/oracle/package-lock.json $(R)/oracle/*.mjs $(NODEDIR)/
	@cd $(NODEDIR) && $(NPM) ci --no-audit --no-fund --silent
	@echo "oracle-env: node $$(cd $(NODEDIR) && $(NODE) --version), npm ci of research/mdparse/oracle/package-lock.json"

oracle-check: oracle-env
	@cd $(NODEDIR) && $(NODE) cjk_oracle.mjs > cjk-oracle.json && $(NODE) commonmark_oracle.mjs > commonmark-oracle.json
	@for f in $(ORACLES); do \
	  cmp -s $(NODEDIR)/$$f tests/data/$$f || { echo "oracle-check: tests/data/$$f differs from a fresh run of its pinned oracle"; exit 1; }; done
	@echo 'oracle-check: markdown-it + markdown-it-cjk-friendly and commonmark.js corpora regenerated byte-identical'

oracles: oracle-env
	cd $(NODEDIR) && $(NODE) cjk_oracle.mjs > $(CURDIR)/tests/data/cjk-oracle.json
	cd $(NODEDIR) && $(NODE) commonmark_oracle.mjs > $(CURDIR)/tests/data/commonmark-oracle.json
