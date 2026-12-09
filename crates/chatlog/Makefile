# chatlog gate (product bundle: CLI, WebAssembly module, the apps/chatlog page).
# Run from the repository root as `make verify.chatlog`, or here as `make verify`.
#
# verify (quick, no network; needs python3 and node; about 30 s on 4 vCPU cold):
#   hygiene    deny(unsafe_code) in lib.rs; `unsafe` only in src/wasm.rs (the
#              exported functions); bundle depends on workspace crates only
#              (checked by the root Makefile)
#   test       cargo test: each synthetic export in apps/chatlog/tests/fixtures
#              (PC, Android, iPhone, CP949, the phone's .zip) reads to its
#              hand-written expected table; the evidence HTML and .xlsx carry
#              the original file's SHA-256 (also checked against NIST vectors),
#              the time they were made and every message's original line
#              numbers; doubtful (possibly pasted) messages are highlighted with
#              the line to check; after masking no hidden name or number is left
#              in the HTML, the workbook, the table or the rows shown; the HTML
#              has no script or outside resource; filters; damaged inputs never
#              panic; golden.json; the CLI
#   wasm       crates/chatlog builds for wasm32-unknown-unknown
#   dist       apps/chatlog/build.py --check: both committed pages are what the
#              app sources build, the engine sources did not change since, the
#              pages fit 1.5 MB, and with the same rustc the embedded engine is
#              byte for byte this checkout's build
#   node       apps/chatlog/tests/dist.test.js on the engine embedded in the
#              committed page and on the fresh wasm build: golden.json matches
#              (load and query JSON, both documents by SHA-256), the original
#              hash agrees with node:crypto, damaged inputs, time ceiling for a
#              300,000-message chat
#
# verify-full (needs openpyxl, LibreOffice and require('playwright') with Chromium):
#   oracle     research/chatlog/open_evidence.py: hashlib, html.parser, openpyxl
#              and LibreOffice read the documents the CLI writes
#   e2e        apps/chatlog/tests/e2e.js opens both pages from disk: a file
#              through the picker, filters, participation, masking, both
#              downloads checked, zip, CP949, a file that is not a chat, the
#              sample, the engine in a Web Worker, zero network requests, no
#              console errors

SHELL := /bin/bash
CARGO ?= cargo
ROOT := ../..
APP := $(ROOT)/apps/chatlog
WASM := $(ROOT)/target/wasm32-unknown-unknown/release/chatlog.wasm
LOG := $(ROOT)/target/chatlog-test.log

.PHONY: verify verify-full hygiene test wasm dist node oracle e2e

verify: hygiene test wasm dist node

hygiene:
	@grep -qx '#!\[deny(unsafe_code)\]' src/lib.rs || { echo 'chatlog: src/lib.rs lacks #![deny(unsafe_code)]'; exit 1; }
	@test "$$(grep -rlw unsafe src --include=*.rs)" = "src/wasm.rs" || { echo 'chatlog: unsafe outside src/wasm.rs'; exit 1; }
	@echo 'chatlog: deny(unsafe_code), unsafe only in the wasm exports'

test:
	@mkdir -p $(ROOT)/target
	@$(CARGO) test -q -p chatlog > $(LOG) 2>&1 || { tail -60 $(LOG); exit 1; }
	@echo "chatlog: cargo test ok ($$(grep -c '^test result: ok' $(LOG)) suites: fixtures, evidence, masking, filters, damaged inputs, golden, cli)"

wasm:
	$(CARGO) build -q --release -p chatlog --lib --target wasm32-unknown-unknown
	@echo "chatlog: wasm32 build ok ($$(wc -c < $(WASM)) bytes before stripping)"

dist: wasm
	@python3 -I $(APP)/build.py --check

node: wasm
	@node $(APP)/tests/dist.test.js
	@node $(APP)/tests/dist.test.js --wasm $(WASM)

verify-full: verify oracle e2e

oracle:
	$(CARGO) build -q --release -p chatlog --bin chatlog
	@python3 -I $(ROOT)/research/chatlog/open_evidence.py $(ROOT)/target/release/chatlog

e2e:
	@node $(APP)/tests/e2e.js
