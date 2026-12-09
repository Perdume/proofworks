# seatplan gate (product bundle: CLI, WebAssembly module, the apps/seatplan page).
# Run from the repository root as `make verify.seatplan`, or here as `make verify`.
#
# verify (quick, no network; needs python3 and node; about 45 s on 4 vCPU warm):
#   hygiene    deny(unsafe_code) in lib.rs; `unsafe` only in src/wasm.rs (the exported
#              functions); bundle depends on workspace crates only (root Makefile)
#   test       cargo test --release:
#              - 5,000 tiny classes (100,000 in verify-full) (seats and groups, every rule kind, previous pairs hard
#                and soft, balance) against enumeration of every arrangement: placed iff
#                one exists, every answer passes the independent checker, "optimal"
#                answers are the best by a cost computed from the arrangement alone, every
#                clash is unsatisfiable on its own and (when minimal) each rule in it is
#                needed, every SAT clash carries a DRAT proof that replays
#              - 400 random classes of 6 to 40 students (4,000 in verify-full): every answer checked, every clash
#                confirmed (re-solved alone, rules dropped one by one, counting clashes
#                recounted by a matching written in the test)
#              - reshuffles differ (>= 18 of 20), same seed same JSON; a 40-student class
#                with 12 rules and mixed partners under 5 s
#              - class lists: .xlsx written by openpyxl, CP949 CSV, pasted TSV, one name a
#                line, "번호 이름 성별" lines; scores into 상/중/하; refusals in words
#              - record file round trip: next time no previous partner or group mate is
#                together again (5 shuffles, both modes); the Excel chart read back
#              - 3,000 mutated inputs through every operation without a panic
#              - golden.json: the native answers the Node test compares against
#   dist       apps/seatplan/build.py --check: both committed pages are what src/ builds
#              around the committed engine, the engine sources did not change since, the
#              pages fit 1.5 MB, the stand-alone page names no external address
#   node       apps/seatplan/tests/dist.test.js on the engine in the committed page and on
#              a fresh wasm32 build: golden.json matches byte for byte, reshuffles keep
#              every rule, memory comes back, a 40-student class timed
#
# verify-full (needs require('playwright') with Chromium):
#   e2e        apps/seatplan/tests/e2e.js opens both pages from disk: an Excel class list,
#              a room with an unused seat, a clash shown and one rule dropped, reshuffle,
#              Excel and record downloads equal to the CLI byte for byte, a hand swap
#              re-checked, groups balanced, the record loaded back as last time (and its
#              clash with a "partners" rule), a pasted list; zero network requests, no
#              console errors

SHELL := /bin/bash
CARGO ?= cargo
ROOT := ../..
APP := $(ROOT)/apps/seatplan
WASM := $(ROOT)/target/wasm32-unknown-unknown/release/seatplan.wasm
LOG := $(ROOT)/target/seatplan-test.log

.PHONY: verify verify-full hygiene test wasm dist node long e2e

verify: hygiene test wasm dist node

hygiene:
	@grep -qx '#!\[deny(unsafe_code)\]' src/lib.rs || { echo 'seatplan: src/lib.rs lacks #![deny(unsafe_code)]'; exit 1; }
	@test "$$(grep -rlw unsafe src --include=*.rs)" = "src/wasm.rs" || { echo 'seatplan: unsafe outside src/wasm.rs'; exit 1; }
	@echo 'seatplan: deny(unsafe_code), unsafe only in the wasm exports'

test:
	@mkdir -p $(ROOT)/target
	@$(CARGO) test -q --release -p seatplan -- --nocapture > $(LOG) 2>&1 || { tail -60 $(LOG); exit 1; }
	@grep -E '^\.*(tiny|random|40 students)' $(LOG) | sed 's/^\.*/seatplan: /'
	@echo "seatplan: cargo test ok ($$(grep -c '^test result: ok' $(LOG)) suites: gate, io, golden, unit)"

wasm:
	$(CARGO) build -q --release -p seatplan --lib --target wasm32-unknown-unknown
	@echo "seatplan: wasm32 build ok ($$(wc -c < $(WASM)) bytes before stripping)"

dist:
	@python3 $(APP)/build.py --check

node: wasm
	@node $(APP)/tests/dist.test.js
	@node $(APP)/tests/dist.test.js --wasm $(WASM)

verify-full: verify long e2e

long:
	@set -o pipefail; SEATPLAN_TINY=100000 SEATPLAN_RANDOM=4000 $(CARGO) test -q --release -p seatplan --test gate -- --nocapture 2>&1 | tee $(ROOT)/target/seatplan-long.log | grep -E '^\.*(tiny|random)|unknown case|panicked|test result' | cut -c1-300 | sed 's/^\.*/seatplan: /'

e2e:
	@node $(APP)/tests/e2e.js
