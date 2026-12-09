# renamer gate (product bundle: CLI, WebAssembly module, the apps/renamer page).
# Run from the repository root as `make verify.renamer`, or here as `make verify`.
#
# verify (quick, no network; needs python3 and node; about 40 s on 4 vCPU cold):
#   hygiene    deny(unsafe_code) in lib.rs; `unsafe` only in src/wasm.rs (the
#              exported functions); bundle depends on workspace crates only
#              (checked by the root Makefile)
#   test       cargo test: fname's own folder cases (teacher folder with a
#              roster, photos by date, cycles and chains, Mac names, fixes and
#              conflicts, copy marks, bad rules, the CSV undo list) and 400
#              seeded random requests through the app's `plan` operation give
#              byte for byte fname::api::plan_json, the names fname's tests
#              expect, steps that run on fname's model folder and an undo that
#              gives every name back, also from the CSV (and the CSV re-saved
#              in CP949); the preview's marks and missing people; the zip
#              records read back by zipkit; the roster and the old -> new table
#              from .xlsx and CP949 CSV fixtures (a title row, `번호` read as
#              출석번호, names without extension widened); the EXIF date; the
#              CLI's plan, zip, apply and undo --apply in a real folder;
#              apps/renamer/tests/golden.json is what the engine gives today
#   wasm       crates/renamer builds for wasm32-unknown-unknown
#   dist       apps/renamer/build.py --check: both committed pages are what the
#              app sources build, the engine sources did not change since, the
#              pages fit 1.5 MB, and with the same rustc the embedded engine is
#              byte for byte this checkout's build
#   node       apps/renamer/tests/dist.test.js on the engine embedded in the
#              committed pages and on the fresh wasm build: every golden
#              request gives fname's plan, preview and undo list; the page's
#              step runner on a model folder that ignores case, and back; a run
#              stopped half way undone; the undo operation on the CSV; the zip
#              as the page builds it read back by `zipkit test` and `zipkit
#              list`; tables, EXIF date, errors; 5,000 files planned < 3 s
#
# verify-full (needs require('playwright') with Chromium, python3, soffice):
#   oracle     research/renamer/oracle.py: LibreOffice re-saves the .xlsx
#              fixtures (as .xlsx and as CSV) and renamer reads the same people
#              and pairs from them; Python's zipfile reads the CLI's zip
#   e2e        apps/renamer/tests/e2e.js: the standalone page on localhost with
#              the folder picker answering with a folder in the origin private
#              file system: the teacher folder planned through the page's
#              controls equal to golden.json, renamed in place by move(), the
#              undo list downloaded first equal to the plan's, "방금 바꾼 것
#              되돌리기" and the saved list both give every name back; the
#              cycle case moves the right bytes; the zip path on file:// equal
#              byte for byte to `renamer zip`; photo dates from EXIF as `renamer
#              plan` reads them; the artifact page's sample through the
#              downloads capability; zero network requests, no console errors

SHELL := /bin/bash
CARGO ?= cargo
ROOT := ../..
APP := $(ROOT)/apps/renamer
WASM := $(ROOT)/target/wasm32-unknown-unknown/release/renamer.wasm
LOG := $(ROOT)/target/renamer-test.log

.PHONY: verify verify-full hygiene test wasm dist node oracle e2e

verify: hygiene test wasm dist node

hygiene:
	@grep -qx '#!\[deny(unsafe_code)\]' src/lib.rs || { echo 'renamer: src/lib.rs lacks #![deny(unsafe_code)]'; exit 1; }
	@test "$$(grep -rlw unsafe src --include=*.rs)" = "src/wasm.rs" || { echo 'renamer: unsafe outside src/wasm.rs'; exit 1; }
	@echo 'renamer: deny(unsafe_code), unsafe only in the wasm exports'

test:
	@mkdir -p $(ROOT)/target
	@$(CARGO) test -q -p renamer -- --nocapture > $(LOG) 2>&1 || { tail -60 $(LOG); exit 1; }
	@grep -oE '(gate|zip|cli): .*' $(LOG) | sed 's/^/renamer: /'
	@echo "renamer: cargo test ok ($$(grep -c '^test result: ok' $(LOG)) suites)"

wasm:
	$(CARGO) build -q --release -p renamer --lib --target wasm32-unknown-unknown
	@echo "renamer: wasm32 build ok ($$(wc -c < $(WASM)) bytes before stripping)"

dist: wasm
	@python3 -I $(APP)/build.py --check

node: wasm
	@$(CARGO) build -q -p zipkit --bin zipkit
	@node $(APP)/tests/dist.test.js
	@node $(APP)/tests/dist.test.js --wasm $(WASM)

verify-full: verify oracle e2e

oracle:
	@$(CARGO) build -q -p renamer --bin renamer
	@python3 -I $(ROOT)/research/renamer/oracle.py

e2e:
	@$(CARGO) build -q -p renamer --bin renamer
	@$(CARGO) build -q -p zipkit --bin zipkit
	@node $(APP)/tests/e2e.js
