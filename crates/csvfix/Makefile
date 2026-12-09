# csvfix gate (product bundle: hanenc + ooxml + zipkit). Run from the repository root as
# `make verify.csvfix`, or here as `make verify`.
#
# verify (quick, no network, no LibreOffice; about 40 s cold on 4 vCPU):
#   hygiene  unsafe code only in src/wasm.rs (the WASM exports); the bundle's
#            zero-external-dependency rule is checked by the root Makefile
#   test     cargo test --release:
#            - reader: equal to csvguard::reader (records, line numbers, RFC 4180 breaks) on
#              every document of up to 8 symbols over a , " LF CR (and 6 over 가 , " CRLF
#              space), 488,280 documents; the same reader for tab ; | ; writer round trips
#            - excel: the Excel reading model on 60 values with known fates
#            - diag: 18 fixed files (UTF-8 with/without BOM, CP949, UTF-16 tab text, mixed,
#              damaged, ; | tab, broken quotes, ragged, Excel tricks, Mac NFD, formulas,
#              spaces, empty) give the reviewed diagnosis in tests/data/diag/*.expect
#            - convert: every fixture in all four outputs (two option sets) reads back to the
#              exact values (xlsx through ooxml::reader, CSV through the reader and decoder);
#              300 random adversarial tables in three encodings likewise; formula guard,
#              CP949 fallbacks, several files, chosen text columns; output is deterministic
#   app      apps/csvfix/dist is fresh (rebuilt from src/ around its WASM) and under 1.5 MB;
#            the WASM and glue inside dist/csvfix.html run in Node and give byte-identical
#            outputs (18 fixtures x 6 settings + 2 multi-file) and identical reports to the CLI
#
# verify-full (needs LibreOffice, openpyxl, Playwright + Chromium): verify, rebuild the WASM
# and dist, then
#   e2e      both editions in Chromium from file://: drop files, read the marked cells,
#            download all four outputs (and formula guard, a hand-picked text column, a
#            hand-picked encoding, three files at once) = CLI bytes; paste a table;
#            0 network requests, 0 console errors
#   oracle   research/csvfix/lo_compare.py: every fixture's .xlsx read back by openpyxl and
#            shown by LibreOffice exactly as written; every prediction compared with what
#            LibreOffice (Korean and US settings) does on import, differences only where a
#            documented Excel-only rule says so

SHELL := /bin/bash
CARGO ?= cargo
PY ?= python3
NODE ?= node
ROOT := ../..
R := $(ROOT)/research/csvfix
APP := $(ROOT)/apps/csvfix
BIN := $(ROOT)/target/release/csvfix
LOG := $(ROOT)/target/csvfix-test.log

.PHONY: verify verify-full hygiene test app dist e2e oracle

verify: hygiene test app

hygiene:
	@grep -qx '#!\[deny(unsafe_code)\]' src/lib.rs || { echo 'csvfix: src/lib.rs lacks #![deny(unsafe_code)]'; exit 1; }
	@! grep -rln 'allow(unsafe_code)' src --include=*.rs | grep -vx 'src/wasm.rs' || { echo 'csvfix: unsafe allowed outside src/wasm.rs'; exit 1; }
	@echo 'csvfix: unsafe code only in src/wasm.rs (WASM exports)'

test:
	@mkdir -p $(ROOT)/target
	$(CARGO) test -q --release -p csvfix > $(LOG) 2>&1 || { tail -60 $(LOG); exit 1; }
	@grep -E '^test result' $(LOG) | awk '{p+=$$4; f+=$$6} END {print "csvfix: " p " tests passed, " f " failed"}'

app:
	$(CARGO) build -q --release -p csvfix
	$(PY) $(APP)/build.py --check
	@if command -v $(NODE) >/dev/null; then $(NODE) $(APP)/tests/node_wasm.mjs $(APP)/dist $(BIN) tests/data/diag; else echo 'csvfix: node missing, app engine check skipped'; fi

verify-full: verify dist e2e oracle

dist:
	$(PY) $(APP)/build.py
	@git -C $(ROOT) diff --quiet -- apps/csvfix/dist || echo 'csvfix: note: rebuilding the WASM here changed dist/ (toolchain difference); the committed dist still passed `app`'

e2e:
	$(NODE) $(APP)/tests/e2e.mjs $(APP)/dist $(BIN) tests/data/diag

oracle:
	$(PY) $(R)/lo_compare.py $(BIN) tests/data/diag $(ROOT)/target/csvfix-lo
