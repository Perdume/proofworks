# depositmatch gate (product bundle: xlsxread + xlslegacy + zipkit + hanenc + csvguard +
# ooxml). Run from the repository root as `make verify.depositmatch`, or here as
# `make verify`.
#
# verify (quick, no network, no LibreOffice; under 2 min cold, 15 s warm on 4 busy vCPU):
#   hygiene  unsafe code only in src/wasm.rs (the WASM exports); the bundle's
#            zero-external-dependency rule is checked by the root Makefile
#   wasm     the library builds for wasm32-unknown-unknown
#   test     cargo test --release: one designed month (20 deposits, 22 people) in seven
#            statement files (.xlsx, BIFF8 .xls, HTML .xls in euc-kr, Excel 2003 XML,
#            CP949 CSV, signed-amount CSV, UTF-16 TSV) x three rosters gives the
#            expected verdicts and statuses (written from the truth, not from the
#            files); small months of a few lines, each about one way to put money under
#            the wrong name; decisions, learned depositor names and the next month; options;
#            errors; 150 random rosters, and 600 of names that stand in each other, with
#            0 wrong 확실 and order independence; 8,000 mutated files without a panic;
#            the CLI; 20,000 deposits timed
#   readers  the result workbook and the roster copy read back by openpyxl (when
#            installed) agree with the --json report
#   app      apps/depositmatch/dist is fresh (rebuilt from src/ around its WASM) and
#            under 1.5 MB; the WASM and glue inside dist/depositmatch.html run in Node
#            and give byte-identical files and identical reports to the CLI
#
# verify-full (needs LibreOffice, Playwright + Chromium):
#   readers  as above plus LibreOffice headless (every sheet exported "as shown")
#   dist     rebuild the WASM and both pages
#   e2e      both editions in Chromium from file://: drop a bank .xls and a roster,
#            pick the suggested person for every 확인 필요 deposit, download both
#            workbooks = CLI bytes; paste a roster; the example; what could not be read
#            is named; a 확실 deposit changed = CLI bytes; 0 network requests, 0 console
#            errors

SHELL := /bin/bash
CARGO ?= cargo
PY ?= python3
NODE ?= node
ROOT := ../..
R := $(ROOT)/research/depositmatch
APP := $(ROOT)/apps/depositmatch
T := $(ROOT)/target/depositmatch-gate
BIN := $(ROOT)/target/release/depositmatch
DECIDE := 13=11,14=12,16=13,17=14+15

.PHONY: verify verify-full hygiene wasm test readers readers-full outputs app dist e2e

verify: hygiene wasm test readers app

hygiene:
	@grep -qx '#!\[deny(unsafe_code)\]' src/lib.rs || { echo 'depositmatch: src/lib.rs lacks #![deny(unsafe_code)]'; exit 1; }
	@! grep -rln 'allow(unsafe_code)' src --include=*.rs | grep -vx 'src/wasm.rs' || { echo 'depositmatch: unsafe allowed outside src/wasm.rs'; exit 1; }
	@! grep -nw unsafe src/lib.rs src/json.rs src/main.rs src/read.rs src/table.rs src/matching.rs src/norm.rs src/report.rs || { echo 'depositmatch: unsafe outside src/wasm.rs'; exit 1; }
	@echo 'depositmatch: unsafe code only in src/wasm.rs (WASM exports)'

wasm:
	$(CARGO) build -q -p depositmatch --lib --target wasm32-unknown-unknown
	@echo 'depositmatch: wasm32-unknown-unknown build ok'

test:
	@rm -rf $(T) && mkdir -p $(T)
	$(CARGO) test -q --release -p depositmatch -- --nocapture > $(T)/test.log 2>&1 || { tail -60 $(T)/test.log; exit 1; }
	@grep -oE '(designed month|small months, [^:]*|decisions|options|errors|randomized[^:]*|depositmatch robustness|command line|depositmatch timing): .*' $(T)/test.log

# the CLI's workbooks and report for the readers (exit 1 = findings, expected here)
outputs:
	@mkdir -p $(T)/out
	$(CARGO) build -q --release -p depositmatch
	@$(BIN) --json --decide $(DECIDE) -o $(T)/out/out.xlsx --roster-out $(T)/out/roster.xlsx \
		tests/data/statement-html.xls tests/data/roster.xlsx > $(T)/out/report.json; test $$? -eq 1
	@printf '이하은\t하은맘\n남궁민서\t남궁민\n윤지호\t윤지후\n강도윤\t강도윤외1\n강서아\t강도윤외1\n' > $(T)/out/learned.txt

readers: outputs
	@if ! command -v $(PY) >/dev/null; then echo 'depositmatch: python3 missing, reader check skipped'; exit 0; fi; \
	DEPOSITMATCH_NO_SOFFICE=1 $(PY) $(R)/check_readers.py $(T)/out

readers-full: outputs
	$(PY) $(R)/check_readers.py $(T)/out

app:
	$(CARGO) build -q --release -p depositmatch
	$(PY) $(APP)/build.py --check
	@if command -v $(NODE) >/dev/null; then $(NODE) $(APP)/tests/node_wasm.mjs $(APP)/dist $(BIN) tests/data; else echo 'depositmatch: node missing, app engine check skipped'; fi

verify-full: verify readers-full dist e2e

dist:
	$(PY) $(APP)/build.py
	@git -C $(ROOT) diff --quiet -- apps/depositmatch/dist || echo 'depositmatch: note: rebuilding the WASM here changed dist/ (toolchain difference); the committed dist still passed `app`'

e2e:
	$(NODE) $(APP)/tests/e2e.mjs $(APP)/dist $(BIN) tests/data
