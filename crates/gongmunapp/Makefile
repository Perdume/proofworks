# gongmunapp gate (product bundle: CLI, WebAssembly module, the apps/gongmun page).
# Run from the repository root as `make verify.gongmunapp`, or here as `make verify`.
#
# verify (quick, no network; needs python3 and node; about 30 s on 4 vCPU cold):
#   hygiene    deny(unsafe_code) in lib.rs; `unsafe` only in src/wasm.rs (the
#              exported functions); bundle depends on workspace crates only
#              (checked by the root Makefile)
#   test       cargo test:
#              - the ten fixture documents in apps/gongmun/tests/fixtures
#                (built from the 편람 and 경기도교육청 guide examples): findings
#                and the fixed text match apps/gongmun/tests/golden.json; each
#                document's findings and fixed lines as written by hand; the
#                fixed text checks again with nothing fixable left (only the
#                listed problems that need a person remain); fixing twice
#                changes nothing; line breaks, CRLF, tabs and full-width
#                spaces kept; 하나씩 고치기 reaches the 전부 고치기 text; the
#                two settings clear exactly their rule
#              - amounts in digits, Korean and mixed forms, 20,000 readings
#                against the engine; weekdays; the comparison rebuilds both
#                texts (3,000 random pairs); the findings JSON equals the
#                engine's on 3,000 random texts; the CLI
#   wasm       crates/gongmunapp builds for wasm32-unknown-unknown
#   dist       apps/gongmun/build.py --check: both committed pages are what the
#              app sources build, the product sources did not change since,
#              the pages fit 1.5 MB, and with the same rustc the embedded
#              engine is byte for byte this checkout's build
#   node       apps/gongmun/tests/dist.test.js on the engine embedded in the
#              committed page and on the fresh wasm build: the ten fixtures
#              match golden.json (native == WASM), one at a time == fix all,
#              each kind fixed alone leaves none of that kind, the shared
#              amount vectors both ways, dates and times, the comparison,
#              errors as metadata, throughput floors
#
# verify-full (needs require('playwright') with Chromium):
#   e2e        apps/gongmun/tests/e2e.js opens both pages from disk: paste,
#              underlines, fix one, undo, fix one kind, fix all, compare, copy,
#              download (and the artifact viewer's save), back to the first
#              text, the settings, a document from the Hangul word processor,
#              a problem left for a person, the amount and date/time tabs, the
#              engine in a Web Worker, zero network requests, no console errors

SHELL := /bin/bash
CARGO ?= cargo
ROOT := ../..
APP := $(ROOT)/apps/gongmun
WASM := $(ROOT)/target/wasm32-unknown-unknown/release/gongmunapp.wasm
LOG := $(ROOT)/target/gongmunapp-test.log

.PHONY: verify verify-full hygiene test wasm dist node e2e

verify: hygiene test wasm dist node

hygiene:
	@grep -qx '#!\[deny(unsafe_code)\]' src/lib.rs || { echo 'gongmunapp: src/lib.rs lacks #![deny(unsafe_code)]'; exit 1; }
	@test "$$(grep -rlw unsafe src --include=*.rs)" = "src/wasm.rs" || { echo 'gongmunapp: unsafe outside src/wasm.rs'; exit 1; }
	@echo 'gongmunapp: deny(unsafe_code), unsafe only in the wasm exports'

test:
	@mkdir -p $(ROOT)/target
	@$(CARGO) test -q -p gongmunapp -- --nocapture > $(LOG) 2>&1 || { tail -60 $(LOG); exit 1; }
	@echo "gongmunapp: cargo test ok ($$(grep -c '^test result: ok' $(LOG)) suites: operations, ten fixture documents, cli)"

wasm:
	$(CARGO) build -q --release -p gongmunapp --lib --target wasm32-unknown-unknown
	@echo "gongmunapp: wasm32 build ok ($$(wc -c < $(WASM)) bytes before stripping)"

dist: wasm
	@python3 -I $(APP)/build.py --check

node: wasm
	@node $(APP)/tests/dist.test.js
	@node $(APP)/tests/dist.test.js --wasm $(WASM)

verify-full: verify e2e

e2e:
	@node $(APP)/tests/e2e.js
