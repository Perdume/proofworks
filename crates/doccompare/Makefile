# doccompare gate (product bundle: wdiff + zipkit + hanenc + hwp5read + the doctext contract).
# Run from the repository root as `make verify.doccompare`, or here as `make verify`.
#
# verify (quick, no network; about 40 s cold on 4 vCPU):
#   hygiene  unsafe code only in src/wasm.rs (the WASM exports); the bundle's
#            zero-external-dependency rule is checked by the root Makefile
#   test     cargo test --release:
#            - fixtures: one contract in two versions as .txt (UTF-8, CP949), .docx
#              (python-docx, LibreOffice, automatic article numbers), .hwpx (python-hwpx),
#              .odt (LibreOffice), .hwp (hwp5read's writer) and with tracked changes (Word,
#              LibreOffice, python-hwpx): all 48 old x new pairs give the same 16 changes in
#              the same places (tests/data/expected.tsv); 64 same-version pairs are equal
#            - properties: 600 random documents with random edits written in five formats:
#              every format pair = text vs text; views, report and CSV hold together
#            - refusals (13 kinds of file with their reason), damage (6,000 mutated files and
#              packages, no panic), speed (about 100 pages), report and CSV shape, options
#   app      apps/doccompare/dist is fresh (rebuilt from src/ around its WASM) and under
#            1.5 MB; the WASM and glue inside dist/doccompare.html run in Node and give the
#            CLI's JSON, report bytes and CSV bytes for every fixture pair and option set
#
# verify-full (needs LibreOffice, python-hwpx, Playwright + Chromium):
#   oracle   the text doccompare reads from every fixture against LibreOffice's own text
#            export (.docx, .odt) and python-hwpx's TextExtractor (.hwpx), and 40 random
#            documents saved by python-docx and LibreOffice compared across formats
#   dist     rebuild the WASM and both pages
#   e2e      both editions in Chromium from file://: drop two files, the change list and
#            both views, next change, options, report and CSV downloads = CLI bytes, paste
#            mode, refusal of a PDF, 0 network requests, 0 console errors

SHELL := /bin/bash
CARGO ?= cargo
PY ?= python3
NODE ?= node
ROOT := ../..
R := $(ROOT)/research/doccompare
APP := $(ROOT)/apps/doccompare
T := $(ROOT)/target/doccompare-gate
BIN := $(ROOT)/target/release/doccompare

.PHONY: verify verify-full hygiene test app oracle dist e2e

verify: hygiene test app

hygiene:
	@grep -qx '#!\[deny(unsafe_code)\]' src/lib.rs || { echo 'doccompare: src/lib.rs lacks #![deny(unsafe_code)]'; exit 1; }
	@! grep -rln 'allow(unsafe_code)' src --include=*.rs | grep -vx 'src/wasm.rs' || { echo 'doccompare: unsafe allowed outside src/wasm.rs'; exit 1; }
	@grep -q 'forbid(unsafe_code)' src/doctext_fake/mod.rs || ! grep -rn 'unsafe' src/doctext_fake src/input.rs src/lin.rs src/view.rs src/report.rs src/csv.rs src/json.rs || { echo 'doccompare: unsafe outside src/wasm.rs'; exit 1; }
	@echo 'doccompare: unsafe code only in src/wasm.rs (WASM exports)'

test:
	@rm -rf $(T) && mkdir -p $(T)
	$(CARGO) test -q --release -p doccompare -- --nocapture --test-threads 4 > $(T)/test.log 2>&1 || { tail -60 $(T)/test.log; exit 1; }
	@grep -oE '(fixtures|properties|refusals|damage|speed|views|report): .*' $(T)/test.log
	@grep -E '^test result' $(T)/test.log | awk '{p+=$$4; f+=$$6} END {print "doccompare: " p " tests passed, " f " failed"}'

app:
	$(CARGO) build -q --release -p doccompare
	$(PY) $(APP)/build.py --check
	@if command -v $(NODE) >/dev/null; then $(NODE) $(APP)/tests/node_wasm.mjs $(APP)/dist $(BIN) tests/data; else echo 'doccompare: node missing, app engine check skipped'; fi

verify-full: verify oracle dist e2e

oracle:
	$(CARGO) build -q --release -p doccompare
	$(PY) $(R)/oracle.py $(BIN) tests/data 40

dist:
	$(PY) $(APP)/build.py
	@git -C $(ROOT) diff --quiet -- apps/doccompare/dist || echo 'doccompare: note: rebuilding the WASM here changed dist/ (toolchain difference); the committed dist still passed `app`'

e2e:
	$(NODE) $(APP)/tests/e2e.mjs $(APP)/dist $(BIN) tests/data
