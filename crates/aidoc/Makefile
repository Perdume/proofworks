# aidoc gate (product bundle: mdparse + docxwrite + hwpxwrite + gongmun + zipkit;
# doctext reads the files back in the tests).
# Run from the repository root as `make verify.aidoc`, or here as `make verify`.
#
# verify (quick, no network):
#   hygiene  unsafe code only in src/wasm.rs (the WASM exports); the bundle's
#            zero-external-dependency rule is checked by the root Makefile
#   test     cargo test --release: 7 AI-answer fixtures (ChatGPT and Claude
#            answers as Markdown and as the browser's HTML copy, a 공문 draft,
#            edge cases) x 3 forms -> .hwpx and .docx, every file checked by the
#            engines' own package checks and read back (outline = recorded);
#            Markdown = HTML copy in every form; clean text without marks; every
#            file read back by doctext (R3-02) = the clean text with list
#            numbers, headings at the model's levels, numbered alike; the
#            공문 form passes the gongmun checker; 600 mutated answers, deep
#            nesting on a small stack, empty answers
#   wasm     the library builds for wasm32-unknown-unknown
#   readers  research/aidoc/oracle.py: every .docx through python-docx and
#            LibreOffice (HTML + text export) and every .hwpx through
#            python-hwpx 7.3.1 (package, schema, open safety, read back line by
#            line and character by character), against the model; skipped with
#            a note when LibreOffice / python-docx / python-hwpx are missing
#   app      apps/aidoc/dist is fresh (rebuilt from src/ around its WASM) and
#            under 1.5 MB; the WASM and glue inside dist/aidoc.html run in Node
#            and give the CLI's JSON, clean text and byte-identical files
#
# verify-full (needs Playwright + Chromium): rebuild the WASM and dist, then
#   e2e      both editions in Chromium from file://: paste a copied answer
#            (text/html + text/plain), 보고서 and 공문, file picker, downloads =
#            CLI bytes, clean copy = `aidoc text`, 0 network requests, 0 console
#            errors

SHELL := /bin/bash
CARGO ?= cargo
PY ?= python3
NODE ?= node
ROOT := ../..
R := $(ROOT)/research/aidoc
APP := $(ROOT)/apps/aidoc
T := $(ROOT)/target/aidoc-gate
BIN := $(ROOT)/target/release/aidoc
ANSWERS := tests/data/answers

.PHONY: verify verify-full hygiene test wasm readers app dist e2e

verify: hygiene test wasm readers app

hygiene:
	@grep -qx '#!\[deny(unsafe_code)\]' src/lib.rs || { echo 'aidoc: src/lib.rs lacks #![deny(unsafe_code)]'; exit 1; }
	@! grep -rln 'allow(unsafe_code)' src --include=*.rs | grep -vx 'src/wasm.rs' || { echo 'aidoc: unsafe allowed outside src/wasm.rs'; exit 1; }
	@echo 'aidoc: unsafe code only in src/wasm.rs (WASM exports)'

test:
	@rm -rf $(T) && mkdir -p $(T)
	$(CARGO) test -q --release -p aidoc -- --nocapture > $(T)/test.log 2>&1 || { tail -60 $(T)/test.log; exit 1; }
	@grep -oE 'aidoc [a-z]+: .*' $(T)/test.log

wasm:
	$(CARGO) build -q --release -p aidoc --lib --target wasm32-unknown-unknown

readers:
	$(CARGO) build -q --release -p aidoc
	@$(PY) $(R)/oracle.py $(BIN) $(T)/oracle $(ANSWERS); s=$$?; \
	if [ $$s -eq 77 ]; then echo 'aidoc: reader oracle skipped (LibreOffice, python-docx or python-hwpx 7.3.1 missing)'; \
	elif [ $$s -ne 0 ]; then exit $$s; fi

app:
	$(CARGO) build -q --release -p aidoc
	$(PY) $(APP)/build.py --check
	@if command -v $(NODE) >/dev/null; then $(NODE) $(APP)/tests/node_wasm.mjs $(APP)/dist $(BIN) $(ANSWERS); else echo 'aidoc: node missing, app engine check skipped'; fi

verify-full: verify dist e2e

dist:
	$(PY) $(APP)/build.py
	@git -C $(ROOT) diff --quiet -- apps/aidoc/dist || echo 'aidoc: note: rebuilding the WASM here changed dist/ (toolchain difference); the committed dist still passed `app`'

e2e:
	$(NODE) $(APP)/tests/e2e.mjs $(APP)/dist $(BIN) $(ANSWERS)
