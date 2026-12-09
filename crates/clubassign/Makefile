# clubassign gate (product bundle: CLI, WebAssembly module, the apps/clubassign page).
# Run from the repository root as `make verify.clubassign`, or here as `make verify`.
#
# verify (quick, no network; needs python3 and node; about 30 s on 4 vCPU warm):
#   hygiene    deny(unsafe_code) in lib.rs; `unsafe` only in src/wasm.rs (the exported
#              functions); bundle depends on workspace crates only (root Makefile)
#   test       cargo test --release:
#              - P31 (research/nondev/probes10/p31_alloc.py) 600 students x 25 clubs from
#                a Google Forms CSV (UTF-8 BOM, grid questions), an Excel file and a CP949
#                CSV with spelling slips: 25 clubs after merging, the same workbook byte for
#                byte, both policies = the probe's flow, Boston and random serial
#                dictatorship never better than the optimum on its own terms
#              - 120 students with fixed places, last year's clubs and 3학년 first: every
#                count, per grade too, = an independent flow (research/clubassign/
#                make_fixtures.py)
#              - 400 tiny random surveys (3,000 in verify-full): the lexicographic policy =
#                enumeration of every assignment, ties broken by the public draw
#              - the certificate sheet handed back: best as written and sorted, refused
#                when one student moves or two swap
#              - the draw: SHA-256 of the seed pinned, the same seed the same bytes
#              - 1,500 mutated inputs without a panic; 5,000 students x 100 clubs timed
#              - golden.json: the native answers the Node test compares against
#   dist       apps/clubassign/build.py --check: both committed pages are what src/ builds
#              around the committed engine, the engine sources did not change since, the
#              pages fit 1.5 MB, the stand-alone page names no external address
#   node       apps/clubassign/tests/dist.test.js on the engine in the committed page and
#              on a fresh wasm32 build: golden.json hash for hash, P31 in three formats,
#              the conditions case, the certificate sheet, CSP, size, 5,000 students timed
#
# verify-full (needs require('playwright') with Chromium and python3 with openpyxl):
#   long       3,000 tiny surveys against enumeration
#   e2e        apps/clubassign/tests/e2e.js opens both pages from disk (LANG=C.UTF-8):
#              P31 from the Google Forms CSV, the Excel, Hangul and CSV downloads equal to
#              the CLI byte for byte, the Excel file checked by openpyxl
#              (research/clubassign/check_result.py), handed back "최선", one student moved
#              "바뀐 결과", sorted by name "최선"; the other policy; the Excel and CP949
#              surveys give the same workbook; the conditions case checked the same way;
#              the sample button; zero network requests, no console errors

SHELL := /bin/bash
CARGO ?= cargo
ROOT := ../..
APP := $(ROOT)/apps/clubassign
WASM := $(ROOT)/target/wasm32-unknown-unknown/release/clubassign.wasm
LOG := $(ROOT)/target/clubassign-test.log

.PHONY: verify verify-full hygiene test wasm dist node long e2e

verify: hygiene test wasm dist node

hygiene:
	@grep -qx '#!\[deny(unsafe_code)\]' src/lib.rs || { echo 'clubassign: src/lib.rs lacks #![deny(unsafe_code)]'; exit 1; }
	@test "$$(grep -rlw unsafe src --include=*.rs)" = "src/wasm.rs" || { echo 'clubassign: unsafe outside src/wasm.rs'; exit 1; }
	@echo 'clubassign: deny(unsafe_code), unsafe only in the wasm exports'

test:
	@mkdir -p $(ROOT)/target
	@$(CARGO) test -q --release -p clubassign -- --nocapture --test-threads=1 > $(LOG) 2>&1 || { tail -60 $(LOG); exit 1; }
	@grep -E '^\.*(p31|cond|tiny|certificate|draw|operations|mutated|speed|golden):' $(LOG) | cut -c1-300 | sed 's/^\.*/clubassign: /'
	@echo "clubassign: cargo test ok ($$(grep -c '^test result: ok' $(LOG)) suites)"

wasm:
	$(CARGO) build -q --release -p clubassign --lib --target wasm32-unknown-unknown
	@echo "clubassign: wasm32 build ok ($$(wc -c < $(WASM)) bytes before stripping)"

dist:
	@python3 $(APP)/build.py --check

node: wasm
	@node $(APP)/tests/dist.test.js
	@node $(APP)/tests/dist.test.js --wasm $(WASM)

verify-full: verify long e2e

long:
	@set -o pipefail; CLUBASSIGN_TINY=3000 $(CARGO) test -q --release -p clubassign --test gate tiny -- --nocapture 2>&1 | grep -E '^tiny|panicked|test result' | cut -c1-300 | sed 's/^/clubassign: /'

e2e:
	@LANG=C.UTF-8 node $(APP)/tests/e2e.js
