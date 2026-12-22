# pdftext gate. Run from the repository root as `make verify.pdftext`, or
# here as `make verify`.
#
# verify (quick, no network, no LibreOffice; about 40 s cold, 8 s warm on 4 vCPU):
#   hygiene   no_std + alloc, forbid(unsafe_code), no `unsafe` in src/
#   nostd     the library builds without std
#   wasm      the library builds for wasm32-unknown-unknown
#   test      cargo test --release:
#             - truth: the 1,441 sentences and cells of the P26 set (1,691 with this
#               engine's own fixtures) all in the text
#             - pdftotext: characters in common 100 % on every synthetic file pdftotext
#               can read (non-embedded CJK fonts on predefined CMaps: truth only)
#             - tables: every cell of the bordered, plain and bank-statement tables,
#               merged headers as spans, two tables on one page kept apart
#             - overprint: 11 copies of a heading -> 1; 333 dot-leader dots all kept
#             - unmapped codes counted (never made up), scans flagged, /Rotate read
#             - columns: 144 pages of 2 to 4 columns read a column at a time; tables
#               without rulings, tabbed lists and list numbers stay in rows
#             - speed: page() >= 1 M glyphs/s
#             - paint: the log judged with maskcheck's rules gives P33's verdict on all
#               15 trap and clean fixtures; turning it on changes nothing else
#             - robust: 2,000 x 4 mutated content streams, CMaps and dumps, token
#               soups, self-drawing forms, 200k-deep arrays, size limits: no panic
#             - cli
#   oracle    with python3: compare.py (pdftotext's recorded text, truth) and
#             tables_check.py (truth tables) through the CLI
#   wasmspeed with node: research/pdftext/wasmbench on every fixture, >= 300 k
#             glyphs/s and the same text as the native CLI
#
# verify-full (network for the public PDFs and AGL; LibreOffice, reportlab, pypdf,
# poppler; about 3 min):
#   fixtures  tests/data rebuilt from the generators byte for byte
#             (research/pdftext/mk_fixtures.py --check)
#   gentables src/tables.rs rebuilt from reportlab's AFM data, the pinned Adobe Glyph
#             List and Python's cp949 codec (research/pdftext/gen_tables.py --check)
#   public    the 3 public Hancom PDFs (research/nondev/probes9/fetch_fx.sh, 234
#             pages, not kept in the repository): characters in common with pdftotext
#             >= 99.9 %, words >= 97 %, and the same text with the paint log on.
#             Skipped with a notice when they cannot be downloaded.
#   fuzz      the robustness tests with 50,000 mutations per target

SHELL := /bin/bash
CARGO ?= cargo
PY ?= python3
ROOT := $(abspath ../..)
R := $(ROOT)/research/pdftext
T := $(ROOT)/target/pdftext-gate
BIN := $(ROOT)/target/release/pdftext
WB := $(R)/wasmbench

.PHONY: verify verify-full hygiene nostd wasm test oracle wasmspeed fixtures gentables public fuzz

verify: hygiene nostd wasm test oracle wasmspeed

hygiene:
	@grep -qx '#!\[no_std\]' src/lib.rs || { echo 'pdftext: src/lib.rs is not #![no_std]'; exit 1; }
	@grep -qx '#!\[forbid(unsafe_code)\]' src/lib.rs || { echo 'pdftext: missing #![forbid(unsafe_code)]'; exit 1; }
	@if grep -rnw unsafe src --include=*.rs | grep -v 'forbid(unsafe_code)'; then echo 'pdftext: unsafe in src/'; exit 1; fi
	@echo 'pdftext: no_std, forbid(unsafe_code), no unsafe blocks'

nostd:
	$(CARGO) build -q -p pdftext --lib --no-default-features

wasm:
	$(CARGO) build -q -p pdftext --lib --no-default-features --target wasm32-unknown-unknown
	@echo 'pdftext: wasm32-unknown-unknown no_std build ok'

test:
	@rm -rf $(T) && mkdir -p $(T)
	$(CARGO) test -q --release -p pdftext -- --nocapture --test-threads 4 > $(T)/test.log 2>&1 || { tail -60 $(T)/test.log; exit 1; }
	@sed -nE 's/^\.*((truth|pdftotext|tables|overprint|unmapped|scanned|rotated|columns|speed|paint|robust|cli): .*)/\1/p' $(T)/test.log

oracle:
	@if ! $(PY) -c 'import unicodedata' 2>/dev/null; then echo 'pdftext: python3 not found: oracle scripts skipped'; exit 0; fi; \
	set -eo pipefail; $(CARGO) build -q --release -p pdftext; \
	$(PY) -I $(R)/compare.py $(BIN) tests/data tests/data/truth.json --min-chars 100 | tail -2; \
	$(PY) -I $(R)/tables_check.py $(BIN) tests/data tests/data/truth.json | tail -1

wasmspeed:
	@if ! command -v node >/dev/null; then echo 'pdftext: node not found: wasm speed skipped'; exit 0; fi; \
	set -e; $(CARGO) build -q --release -p pdftext; \
	$(CARGO) build -q --release --manifest-path $(WB)/Cargo.toml --target wasm32-unknown-unknown --target-dir $(ROOT)/target/pdftext-wasmbench; \
	node $(WB)/bench.mjs $(ROOT)/target/pdftext-wasmbench/wasm32-unknown-unknown/release/pdftext_wasmbench.wasm 300000 $(BIN) tests/data/*.dump

verify-full: verify fixtures gentables public fuzz

fixtures:
	@command -v soffice >/dev/null || { echo 'pdftext: verify-full needs LibreOffice (soffice)'; exit 1; }
	$(PY) -I $(R)/mk_fixtures.py tests/data --check

gentables:
	$(PY) -I $(R)/gen_tables.py - src/tables.rs --check

public:
	@mkdir -p $(T)/dl $(T)/pub; \
	if ! sh $(ROOT)/research/nondev/probes9/fetch_fx.sh $(T)/dl >/dev/null 2>&1; then \
	  echo 'pdftext: NOTICE: the public Hancom PDFs could not be downloaded: public gate skipped'; exit 0; fi; \
	set -eo pipefail; $(CARGO) build -q --release -p pdftext; \
	$(PY) -I $(R)/dump.py --dir $(T)/dl $(T)/pub; \
	$(PY) -I $(R)/compare.py $(BIN) $(T)/pub --min-chars 99.9 --min-words 97; \
	set -o pipefail; PDFTEXT_PUBLIC=$(T)/pub $(CARGO) test -q --release -p pdftext --test paint public_paint_on_off -- --nocapture 2>&1 | sed -nE 's/^\.*((paint: |thread .*panicked).*)/\1/p'

fuzz:
	set -o pipefail; PDFTEXT_FUZZ=50000 $(CARGO) test -q --release -p pdftext --test robust -- --nocapture 2>&1 | sed -nE 's/^\.*((robust: |thread .*panicked|test result: FAILED).*)/\1/p'
