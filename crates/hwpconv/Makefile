# hwpconv gate (product bundle: hwp5read + docxwrite + hwpxwrite + zipkit;
# doctext reads the files back in the tests).
# Run from the repository root as `make verify.hwpconv`, or here as `make verify`.
#
# verify (quick, no network):
#   hygiene  unsafe code only in src/wasm.rs (the WASM exports); the bundle's
#            zero-external-dependency rule is checked by the root Makefile
#   test     cargo test --release on documents written record by record
#            (tests/common, hwp5read's fixture writer): every format; .docx and
#            .hwpx pass the writers' package checks and read back as the model
#            predicts, and doctext (R3-02) reads the same text and table sizes;
#            pictures byte-identical; Markdown escapes, merged-cell tables, notes;
#            compressed = plain file; the report's counts and findings; locked
#            and foreign files refused with their reason; many files in one zip;
#            3,000 damaged files converted without a panic; the command line
#   wasm     the library builds for wasm32-unknown-unknown
#   app      apps/hwpconv/dist is fresh (rebuilt from src/ around its WASM) and
#            under 1.5 MB; the WASM and glue inside dist/hwpconv.html run in Node
#            and give the CLI's files byte for byte and its report
#
# verify-full (needs network once for the corpus, LibreOffice, python-docx,
# pdftotext, Node, Playwright + Chromium):
#   gate     hwp5read's gate documents (research/hwp5read: 24 press releases and
#            pyhwp's sample, SHA-256 pinned, not in the repository) through the
#            page's WASM in Node: .docx via LibreOffice to text and .hwpx via
#            doctext match hwp5read's text at >= 0.98 (in order) and the
#            published PDF at the corpus minimum; table rows and columns equal
#            and in order (python-docx, doctext); the distribution document
#            refused as locked; WASM = CLI for all formats and the zip of many
#   dist     rebuild the WASM and both editions
#   e2e      both editions in Chromium from file://: drop several .hwp, preview,
#            report, every download = CLI bytes, the zip of many, a locked file
#            explained, 0 network requests, 0 console errors

SHELL := /bin/bash
CARGO ?= cargo
PY ?= python3
NODE ?= node
ROOT := ../..
R := $(ROOT)/research/hwpconv
APP := $(ROOT)/apps/hwpconv
T := $(ROOT)/target/hwpconv-gate
BIN := $(ROOT)/target/release/hwpconv
FX ?= $(ROOT)/target/hwp5read-fixtures

.PHONY: verify verify-full hygiene test wasm app gate dist e2e

verify: hygiene test wasm app

hygiene:
	@grep -qx '#!\[deny(unsafe_code)\]' src/lib.rs || { echo 'hwpconv: src/lib.rs lacks #![deny(unsafe_code)]'; exit 1; }
	@! grep -rln 'allow(unsafe_code)' src --include=*.rs | grep -vx 'src/wasm.rs' || { echo 'hwpconv: unsafe allowed outside src/wasm.rs'; exit 1; }
	@echo 'hwpconv: unsafe code only in src/wasm.rs (WASM exports)'

test:
	@rm -rf $(T) && mkdir -p $(T)
	$(CARGO) test -q --release -p hwpconv -- --nocapture --test-threads 4 > $(T)/test.log 2>&1 || { tail -60 $(T)/test.log; exit 1; }
	@grep -oE '(docx|hwpx|markdown|report|refusals|bundle|damage|cli): .*' $(T)/test.log
	@grep -E '^test result' $(T)/test.log | awk '{p+=$$4; f+=$$6} END {print "hwpconv: " p " tests passed, " f " failed"}'

wasm:
	$(CARGO) build -q --release -p hwpconv --lib --target wasm32-unknown-unknown

app:
	$(CARGO) build -q --release -p hwpconv
	$(PY) $(APP)/build.py --check
	@if command -v $(NODE) >/dev/null; then $(NODE) $(APP)/tests/node_wasm.mjs $(APP)/dist $(BIN) $(T)/node; else echo 'hwpconv: node missing, app engine check skipped'; fi

verify-full: verify gate dist e2e

gate:
	$(CARGO) build -q --release -p hwpconv -p hwp5read -p doctext
	@mkdir -p $(FX)/corpus
	$(PY) $(ROOT)/research/hwp5read/fetch_corpus.py $(FX)/corpus
	@sh $(ROOT)/research/hwp5read/fetch_sample.sh $(FX)/sample
	$(PY) $(R)/gate.py $(APP)/dist $(ROOT)/target/release $(FX)/corpus $(T)/gate $(FX)/sample/sample-5017.hwp

dist:
	$(PY) $(APP)/build.py
	@git -C $(ROOT) diff --quiet -- apps/hwpconv/dist || echo 'hwpconv: note: rebuilding the WASM here changed dist/ (toolchain difference); the committed dist still passed `app`'

e2e:
	$(CARGO) build -q --release -p hwpconv
	$(NODE) $(APP)/tests/e2e.mjs $(APP)/dist $(BIN) $(T)/e2e
