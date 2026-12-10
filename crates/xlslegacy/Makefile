# xlslegacy gates. Run from the repository root as `make verify.xlslegacy`, or here as `make verify`.
#
#   make verify       quick gate (no network, no LibreOffice; about 40 s cold on 4 vCPU):
#     hygiene         no_std, forbid(unsafe_code), no `unsafe` in src/
#                     (zero external dependencies is checked by the root Makefile; the one
#                     dev-dependency is the workspace's hanenc, for the CP949 comparison)
#     nostd, wasm     the library builds without std, and for wasm32-unknown-unknown
#     test            cargo test --release:
#                     - unit: RK numbers, number text, R1C1 to A1, numbers and dates typed
#                       into HTML cells, kind detection, character set labels; xlsxread's
#                       number format, date and XML tests (the copied modules)
#                     - fixtures: 12 hand-made files (BIFF8 strings cut by CONTINUE in
#                       every way, BIFF5 in CP949, a bare BIFF stream, wrong sheet
#                       offsets, XOR and RC4 passwords, an encrypted .xlsx, a bank's
#                       euc-kr HTML, Excel's HTML, UTF-16 HTML, Excel 2003 XML in UTF-8
#                       and euc-kr) give their reviewed output
#                     - oracle: 37 workbooks LibreOffice saved as Excel 97-2003 (19,453
#                       cells, the 2,600-row bank statement gate among them) read exactly
#                       as recorded from xlsxread's reading of LibreOffice's .xlsx
#                     - robust: 32,000 mutated files without a panic, CP949 against
#                       hanenc on all 65,536 pairs and 20,000 byte strings, size limits,
#                       4x input = about 4x time (also for formula chains, 64 KiB shared
#                       formulas, hostile HTML, compound files of many streams)
#   make verify-full  verify, then
#     oracle          LibreOffice and openpyxl (research/xlslegacy/oracle.py): 400 random
#                     workbooks (xlsxread's gen.py, seed 3), the bank statement gate
#                     (gen_bank.py: 2,600 rows, long memos) and 400 formula workbooks
#                     (gen_formulas.py, seed 11): every value equals openpyxl's from the
#                     original, every cell equals xlsxread's from LibreOffice's .xlsx;
#                     every difference must be a documented kind
#     handmade        the hand-made files against values written by hand (handmade.py --check)
#     drift           the recorded subset, the hand-made files and the CP949 tables
#                     regenerate identically; numfmt, date, dec and xml equal xlsxread's
#     big             25 MB against 100 MB of BIFF8, HTML and Excel 2003 XML: linear
SHELL := /bin/bash
CARGO ?= cargo
PY ?= python3
ROOT := ../..
R := $(ROOT)/research/xlslegacy
BIN := $(ROOT)/target/release/xlslegacy
XBIN := $(ROOT)/target/release/xlsxread
W ?= /tmp/xlslegacy-full
LOG := $(ROOT)/target/xlslegacy-test.log

.PHONY: verify verify-full hygiene nostd wasm test oracle handmade drift big

verify: hygiene nostd wasm test

hygiene:
	@grep -qx '#!\[no_std\]' src/lib.rs || { echo 'xlslegacy: src/lib.rs is not #![no_std]'; exit 1; }
	@grep -qx '#!\[forbid(unsafe_code)\]' src/lib.rs || { echo 'xlslegacy: missing #![forbid(unsafe_code)]'; exit 1; }
	@if grep -rnwE 'unsafe' src --include=*.rs | grep -v 'forbid(unsafe_code)'; then echo 'xlslegacy: unsafe in src/'; exit 1; fi
	@echo 'xlslegacy: no_std, forbid(unsafe_code), no unsafe blocks'

nostd:
	$(CARGO) build -q -p xlslegacy --lib --no-default-features

wasm:
	$(CARGO) build -q -p xlslegacy --lib --no-default-features --target wasm32-unknown-unknown
	@echo 'xlslegacy: wasm32-unknown-unknown no_std build ok'

test:
	@mkdir -p $(ROOT)/target
	$(CARGO) test -q --release -p xlslegacy -- --nocapture --test-threads 4 > $(LOG) 2>&1 || { tail -60 $(LOG); exit 1; }
	@grep -oE '(fixtures|oracle|robust):.*' $(LOG)
	@grep -E '^test result' $(LOG) | awk '{p+=$$4; f+=$$6} END {print "xlslegacy: " p " tests passed, " f " failed"}'

verify-full: verify oracle handmade drift big

# oracle.py clears its LibreOffice folder; the generators replace their own files
oracle:
	$(CARGO) build -q --release -p xlslegacy -p xlsxread
	rm -rf $(W)/corpus && mkdir -p $(W)/corpus
	$(PY) $(ROOT)/research/xlsxread/gen.py $(W)/corpus 400 3
	$(PY) $(R)/gen_formulas.py $(W)/corpus 400 11
	$(PY) $(R)/gen_bank.py $(W)/corpus/bank.xlsx 19
	$(PY) $(R)/oracle.py $(BIN) $(XBIN) $(W)/corpus $(W)/work

handmade:
	$(CARGO) build -q --release -p xlslegacy
	$(PY) $(R)/handmade.py $(W)/hand --check $(BIN)

drift:
	$(CARGO) build -q --release -p xlslegacy -p xlsxread
	rm -rf $(W)/sub && mkdir -p $(W)/sub
	$(PY) $(ROOT)/research/xlsxread/gen.py $(W)/sub 24 9
	$(PY) $(R)/gen_formulas.py $(W)/sub 12 5
	$(PY) $(R)/gen_bank.py $(W)/sub/bank.xlsx 19 --short
	$(PY) $(R)/oracle.py $(BIN) $(XBIN) $(W)/sub $(W)/subwork --record $(W)/rec > /dev/null
	diff -q $(W)/rec/expected.tsv tests/data/oracle/expected.tsv
	$(PY) $(R)/handmade.py $(W)/hand
	@for f in $(W)/hand/*; do cmp -s $$f tests/data/hand/$$(basename $$f) || { echo "xlslegacy: $$(basename $$f) differs from handmade.py's output"; exit 1; }; done
	$(PY) $(R)/gen_cp949.py $(W)/tables
	cmp $(W)/tables/ksx1001.bin src/tables/ksx1001.bin
	cmp $(W)/tables/hangul.bin src/tables/hangul.bin
	@for m in numfmt date dec xml; do cmp -s src/$$m.rs $(ROOT)/crates/xlsxread/src/$$m.rs || { echo "xlslegacy: src/$$m.rs differs from xlsxread's (copy it again)"; exit 1; }; done
	@echo 'xlslegacy: recorded oracle subset, hand-made files and CP949 tables regenerate identically; numfmt, date, dec, xml equal xlsxread'"'"'s'

big:
	set -o pipefail; $(CARGO) test -q --release -p xlslegacy --test robust hundred_mb -- --ignored --nocapture 2>&1 | grep -E 'hundred_mb|test result'
