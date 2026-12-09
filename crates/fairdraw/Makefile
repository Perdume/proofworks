# fairdraw gate (product bundle: CLI, WebAssembly module, the apps/fairdraw page).
# Run from the repository root as `make verify.fairdraw`, or here as `make verify`.
#
# verify (quick, no network; needs python3 and node; about 25 s on 4 vCPU from a cold build):
#   hygiene    deny(unsafe_code) in lib.rs; `unsafe` only in src/wasm.rs (the exported
#              functions); bundle depends on workspace crates only (root Makefile)
#   test       cargo test --release (tests/gate.rs):
#              - vectors: drawproof SPEC.md's six examples typed as the page sends them
#                (byte order mark, CR LF, "03, 11 + 보너스 07"), made byte for byte through
#                announce -> draw, verified against their fingerprint
#              - tamper: a changed roster line, seed digit, secret, public value, title,
#                fingerprint, result name, swapped result lines, a dropped roster line: each
#                refused by the check that should catch it; a re-made consistent record
#                passes alone and is refused against the published fingerprint
#              - fuzz: 20,000 randomly edited records (200,000 in verify-full): an accepted
#                one is always the same draw (line ends, spaces, a byte order mark tidied)
#              - files: openpyxl and ooxml .xlsx (hidden sheet skipped), CP949 CSV, UTF-16,
#                pasted ranges, 동·호 columns, phone numbers cut to four digits, refusals
#              - keep file round trip; changed roster, secret or announcement refused
#              - notices, 3,000 mutated inputs through every operation, golden.json, a
#                100,000-entry draw
#   dist       apps/fairdraw/build.py --check: both committed pages are what src/ builds
#              around the committed engine, the engine sources did not change since, the
#              pages fit 1.5 MB, the stand-alone page names no external address
#   node       apps/fairdraw/tests/dist.test.js on the engine in the committed page and on
#              a fresh wasm32 build: golden.json, SPEC.md records, tampered records refused,
#              memory comes back, a 100,000-entry draw timed
#
# verify-full (needs research/drawproof's Python reference and require('playwright')):
#   drift      research/fairdraw/spec_cases.py --check: the typed SPEC.md cases equal the
#              Python reference
#   crosscheck records made by the CLI (every kind, fresh secrets) verified by the Python
#              reference, and refused by it with a changed roster line
#   long       the record fuzz with 200,000 edits
#   e2e        apps/fairdraw/tests/e2e.js opens both pages from disk: an Excel roster, the
#              commitment card, keep and roster downloads, the draw equal to the CLI byte for
#              byte, the record checked in another browser (pass; a changed roster line, seed
#              digit, swapped result lines and another fingerprint refused), the keep file
#              drawn again in a third browser, assignment/tiers/groups; zero network
#              requests, no console errors

SHELL := /bin/bash
CARGO ?= cargo
PY ?= python3 -I
ROOT := ../..
APP := $(ROOT)/apps/fairdraw
WASM := $(ROOT)/target/wasm32-unknown-unknown/release/fairdraw.wasm
LOG := $(ROOT)/target/fairdraw-test.log

.PHONY: verify verify-full hygiene test wasm dist node drift crosscheck long e2e

verify: hygiene test wasm dist node

hygiene:
	@grep -qx '#!\[deny(unsafe_code)\]' src/lib.rs || { echo 'fairdraw: src/lib.rs lacks #![deny(unsafe_code)]'; exit 1; }
	@test "$$(grep -rlw unsafe src --include=*.rs | grep -v cli_std.rs)" = "src/wasm.rs" || { echo 'fairdraw: unsafe outside src/wasm.rs'; exit 1; }
	@echo 'fairdraw: deny(unsafe_code), unsafe only in the wasm exports'

test:
	@mkdir -p $(ROOT)/target
	@$(CARGO) test -q --release -p fairdraw -- --nocapture --test-threads 4 > $(LOG) 2>&1 || { tail -60 $(LOG); exit 1; }
	@grep -oE '(vectors|tamper|fuzz|files|keep|notices|ops|golden|perf): .*' $(LOG) | sed 's/^/fairdraw: /'
	@grep -E '^test result' $(LOG) | awk '{p+=$$4; f+=$$6} END {print "fairdraw: " p " tests passed, " f " failed"}'

wasm:
	$(CARGO) build -q --release -p fairdraw --lib --target wasm32-unknown-unknown
	@echo "fairdraw: wasm32 build ok ($$(wc -c < $(WASM)) bytes before stripping)"

dist:
	@python3 $(APP)/build.py --check

node: wasm
	@node $(APP)/tests/dist.test.js | grep -E '^(FAIL|fairdraw)|^  ' ; test $${PIPESTATUS[0]} -eq 0
	@node $(APP)/tests/dist.test.js --wasm $(WASM) | grep -E '^(FAIL|fairdraw)|^  ' ; test $${PIPESTATUS[0]} -eq 0

verify-full: verify drift crosscheck long e2e

drift:
	@$(PY) $(ROOT)/research/fairdraw/spec_cases.py --check

crosscheck:
	@$(CARGO) build -q --release -p fairdraw --bin fairdraw
	@$(PY) $(ROOT)/research/fairdraw/crosscheck.py $(ROOT)/target/release/fairdraw

long:
	@FAIRDRAW_FUZZ=200000 $(CARGO) test -q --release -p fairdraw --test gate fuzz_records -- --nocapture 2>&1 | grep -E 'fuzz: |panicked|FAILED' | sed 's/^\.*/fairdraw: /'; test $${PIPESTATUS[0]} -eq 0

e2e:
	@node $(APP)/tests/e2e.js
