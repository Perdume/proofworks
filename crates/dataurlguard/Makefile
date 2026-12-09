# dataurlguard gates (candidates/CANDIDATES-8.md §4). Run from the repository root as
# `make verify.dataurlguard`, or here as `make verify`.
#
# verify (quick, no network; ~20 s on 4 vCPU from a cold build):
#   hygiene   no_std + alloc, forbid(unsafe_code), no `unsafe` in src/
#             (zero external dependencies is checked by the root Makefile)
#   wasm      the library builds for wasm32-unknown-unknown without std
#   test      cargo test --release:
#             - wpt: data-urls.json 72/72, base64.json 80/80, mime-types.json +
#               generated-mime-types.json 958/958, urltestdata.json every
#               non-special absolute case 229/229 (all fields)
#             - models: 5 backend models equal the recorded real
#               implementations on all 2,683 corpus inputs
#             - canon: 2,127 canonical forms read the same (type, body; charset
#               but Bun) in all 9 recorded implementations; canonical forms
#               are fixed points with no finding
#             - quirks: every recorded Chromium divergence has a quirk flag
#             - fuzz: forgiving-base64 = spec-literal reference on all
#               2,396,745 strings of length <= 7; base64 bodies and the
#               ;base64 marker exhaustively; URL serialization idempotence
#               and random-URL robustness (100,000 each)
#             - matrix: README.md divergence table recomputed from the record
#             - cli
#
# verify-full (needs network once for research/dataurlguard/setup.sh; python3,
# php, node, bun and the preinstalled Playwright Chromium):
#   oracles   re-run the 9 implementations on both corpora and require the
#             committed records byte for byte (detects implementation drift)
#   fresh     5,000 new grammar inputs (seed 2): models = real backends,
#             dataurlguard = jsdom, canonical forms read alike everywhere
#   atob      forgiving-base64 = Node's atob() on all 299,593 strings of
#             length <= 6 over a hostile alphabet
#
# record (not a gate): regenerate corpora and records after a deliberate
# change (implementation upgrade, new corpus inputs, canonical form change).

SHELL := /bin/bash
CARGO ?= cargo
PY ?= python3
ROOT := ../..
R := $(ROOT)/research/dataurlguard
D := tests/data
LOG := $(ROOT)/target/dataurlguard-test.log
TMP := $(or $(TMPDIR),/tmp)
DUMP := $(ROOT)/target/release/examples/dump
ALPHABET := 41772b3d200c2de9

.PHONY: verify verify-full hygiene wasm test build oracles fresh atob record

verify: hygiene wasm test
	@echo "dataurlguard: all quick gates passed"

hygiene:
	@grep -qx '#!\[no_std\]' src/lib.rs || { echo 'dataurlguard: src/lib.rs is not #![no_std]'; exit 1; }
	@grep -qx '#!\[forbid(unsafe_code)\]' src/lib.rs || { echo 'dataurlguard: missing #![forbid(unsafe_code)]'; exit 1; }
	@! grep -rnw unsafe src --include=*.rs | grep -v 'forbid(unsafe_code)' || { echo 'dataurlguard: unsafe in src/'; exit 1; }
	@echo 'dataurlguard: no_std, forbid(unsafe_code), no unsafe blocks'

wasm:
	$(CARGO) build -q -p dataurlguard --lib --no-default-features --target wasm32-unknown-unknown
	@echo 'dataurlguard: wasm32-unknown-unknown no_std build ok'

test:
	@mkdir -p $(ROOT)/target
	$(CARGO) test -q --release -p dataurlguard -- --nocapture > $(LOG) 2>&1 || { tail -60 $(LOG); exit 1; }
	@grep -oE '(wpt |model |canonical: |quirks: |fuzz: |matrix: ).*' $(LOG)
	@grep -E '^test result' $(LOG) | awk '{p+=$$4; f+=$$6} END {print "dataurlguard: " p " tests passed, " f " failed"}'

build:
	$(CARGO) build -q --release -p dataurlguard --bin dataurlguard --example dump

verify-full: verify build oracles fresh atob

oracles: build
	$(R)/setup.sh
	$(PY) $(R)/oracles.py $(D)/corpus.json --check $(D)/oracle-record.json
	$(DUMP) canon $(D)/corpus.json > $(TMP)/dug-canon.json
	@cmp -s $(TMP)/dug-canon.json $(D)/canon-corpus.json || { echo 'dataurlguard: canon-corpus.json is stale'; exit 1; }
	$(PY) $(R)/oracles.py $(D)/canon-corpus.json --check $(D)/canon-record.json

fresh: build
	$(R)/setup.sh
	$(PY) $(R)/fresh.py $(DUMP) 2 5000

atob: build
	$(DUMP) base64 $(ALPHABET) 6 > $(TMP)/dug-ours.txt
	node $(R)/atob.mjs $(ALPHABET) 6 > $(TMP)/dug-atob.txt
	@cmp -s $(TMP)/dug-ours.txt $(TMP)/dug-atob.txt || { echo 'dataurlguard: forgiving-base64 differs from atob()'; exit 1; }
	@echo "dataurlguard: forgiving-base64 = Node atob() on $$(wc -l < $(TMP)/dug-ours.txt) strings"

record: build
	$(R)/setup.sh
	$(PY) $(R)/gen_corpus.py $(D)/data-urls.json $(D)/corpus.json
	$(PY) $(R)/oracles.py $(D)/corpus.json --write $(D)/oracle-record.json
	$(DUMP) canon $(D)/corpus.json > $(D)/canon-corpus.json
	$(PY) $(R)/oracles.py $(D)/canon-corpus.json --write $(D)/canon-record.json
