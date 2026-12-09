# panelassign gate (product bundle: CLI, WebAssembly module, the apps/panelassign page).
# Run from the repository root as `make verify.panelassign`, or here as `make verify`.
#
# verify (quick, no network; needs python3 and node; about 30 s on 4 vCPU warm):
#   hygiene    deny(unsafe_code) in lib.rs; `unsafe` only in src/wasm.rs (the exported
#              functions); bundle depends on workspace crates only (root Makefile)
#   test       cargo test --release:
#              - 3,000 tiny random flow instances (30,000 in verify-full) against
#                enumeration of every assignment: the optimum, the certificate accepted,
#                every worse assignment refused under it, over-capacity refused, a tight
#                potential moved by one refused
#              - 400 tiny panels and 600 tiny time requests (both policies, 1~3지망 and
#                checkbox answers): the lexicographic policy = enumeration
#              - P35 (research/nondev/probes11/p35_panel.py) at 120, 400 and 1,000
#                applicants from .xlsx files: empty seats, score-0 assignments and score
#                total = the probe's flow, greedy = the probe's greedy, exclusions and
#                quotas from the tables, certificate checked
#              - the unsolvable case: B03 and why; P31 (probes10/p31_alloc.py) time cases
#              - same input, same JSON and same .xlsx bytes; panel_verify refuses broken
#                claims; 7,500 mutated inputs without a panic
#              - golden.json: the native answers the Node test compares against
#   dist       apps/panelassign/build.py --check: both committed pages are what src/
#              builds around the committed engine, the engine sources did not change
#              since, the pages fit 1.5 MB, the stand-alone page names no external address
#   node       apps/panelassign/tests/dist.test.js on the engine in the committed page
#              and on a fresh wasm32 build: golden.json hash for hash, P35 and P31 numbers,
#              the certificate check, CSP, size, the 1,000-applicant case timed
#
# verify-full (needs require('playwright') with Chromium and python3 with openpyxl):
#   long       30,000 tiny flow instances
#   e2e        apps/panelassign/tests/e2e.js opens both pages from disk: P35 400 x 40 x 3
#              from .xlsx files, the Excel and Hangul downloads equal to the CLI byte for
#              byte, the Excel file checked by openpyxl (research/panelassign/
#              check_result.py: exclusions, quotas, 3 different reviewers, score total =
#              P35 flow), the certificate button; the unsolvable case shown with its
#              reason; 60 checkbox answers over 40 times (without a time = P31 flow, Excel
#              checked); the sample buttons; zero network requests, no console errors

SHELL := /bin/bash
CARGO ?= cargo
ROOT := ../..
APP := $(ROOT)/apps/panelassign
WASM := $(ROOT)/target/wasm32-unknown-unknown/release/panelassign.wasm
LOG := $(ROOT)/target/panelassign-test.log

.PHONY: verify verify-full hygiene test wasm dist node long e2e

verify: hygiene test wasm dist node

hygiene:
	@grep -qx '#!\[deny(unsafe_code)\]' src/lib.rs || { echo 'panelassign: src/lib.rs lacks #![deny(unsafe_code)]'; exit 1; }
	@test "$$(grep -rlw unsafe src --include=*.rs)" = "src/wasm.rs" || { echo 'panelassign: unsafe outside src/wasm.rs'; exit 1; }
	@echo 'panelassign: deny(unsafe_code), unsafe only in the wasm exports'

test:
	@mkdir -p $(ROOT)/target
	@$(CARGO) test -q --release -p panelassign -- --nocapture --test-threads=1 > $(LOG) 2>&1 || { tail -60 $(LOG); exit 1; }
	@grep -E '^\.*(tiny|panel|slots|p35|unsolvable|operations|mutated|golden)' $(LOG) | cut -c1-260 | sed 's/^\.*/panelassign: /'
	@echo "panelassign: cargo test ok ($$(grep -c '^test result: ok' $(LOG)) suites)"

wasm:
	$(CARGO) build -q --release -p panelassign --lib --target wasm32-unknown-unknown
	@echo "panelassign: wasm32 build ok ($$(wc -c < $(WASM)) bytes before stripping)"

dist:
	@python3 $(APP)/build.py --check

node: wasm
	@node $(APP)/tests/dist.test.js
	@node $(APP)/tests/dist.test.js --wasm $(WASM)

verify-full: verify long e2e

long:
	@set -o pipefail; PANELASSIGN_TINY=30000 $(CARGO) test -q --release -p panelassign --test gate tiny -- --nocapture 2>&1 | grep -E '^tiny|panicked|test result' | cut -c1-300 | sed 's/^/panelassign: /'

e2e:
	@LANG=C.UTF-8 node $(APP)/tests/e2e.js
