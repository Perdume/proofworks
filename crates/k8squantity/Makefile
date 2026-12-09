# k8squantity gate. Run from the repository root as `make verify.k8squantity`,
# or here as `make verify`.
#
# verify (quick, no network, no Go; ~40 s on 4 vCPU from a cold build):
#   hygiene   no_std + alloc, forbid(unsafe_code), no `unsafe` in src/;
#             unsafe lives only in the separate k8squantity-ffi export crate
#   wasm      core builds for wasm32-unknown-unknown without std; the FFI
#             crate builds to k8squantity_ffi.wasm
#   test      cargo test --release: replay of every Go-oracle label in
#             tests/data (realistic, round-4 random, exhaustive, boundary,
#             fuzz, Cmp/Add/Sub pairs, Mul, UnmarshalJSON tokens) byte for
#             byte; round trip, canonical fixed point, exact total order;
#             unit tests for inputs the oracle cannot finish
#   ffi       C ABI unit test, and (if node is installed) the same oracle
#             labels replayed through the wasm build from JavaScript
#
# verify-full (needs Go; network on the first oracle build):
#   oracle    build the pinned apimachinery v0.37.3 oracle
#   relabel   regenerate every corpus and re-label it with the oracle; the
#             result must equal tests/data byte for byte (detects drift)
#   fresh     FRESH_N new quantities and FRESH_N/4 pairs from a seed never
#             checked in, labeled live by the oracle: 0 mismatches

SHELL := /bin/bash
CARGO ?= cargo
PY ?= python3
NODE ?= node
ROOT := ../..
R := $(ROOT)/research/k8squantity
ORACLE := $(R)/oracle/bin/oracle
K8SQ := $(ROOT)/target/release/k8sq
WASM := $(ROOT)/target/wasm32-unknown-unknown/release/k8squantity_ffi.wasm
FRESH_SEED ?= 31337
FRESH_N ?= 200000
D := tests/data
TMP := /tmp/k8squantity-verify-full

.PHONY: verify verify-full hygiene wasm test ffi oracle relabel fresh

verify: hygiene wasm test ffi

hygiene:
	@grep -qx '#!\[no_std\]' src/lib.rs || { echo 'k8squantity: src/lib.rs is not #![no_std]'; exit 1; }
	@grep -qx '#!\[forbid(unsafe_code)\]' src/lib.rs || { echo 'k8squantity: missing #![forbid(unsafe_code)]'; exit 1; }
	@! grep -rnw unsafe src --include=*.rs | grep -v 'no `unsafe`' || { echo 'k8squantity: unsafe in src/'; exit 1; }
	@echo 'k8squantity: no_std, forbid(unsafe_code), no unsafe blocks'

wasm:
	$(CARGO) build -q -p k8squantity --lib --no-default-features --target wasm32-unknown-unknown
	$(CARGO) build -q --release -p k8squantity-ffi --target wasm32-unknown-unknown
	@echo "k8squantity: wasm32 no_std build ok; k8squantity_ffi.wasm $$(stat -c %s $(WASM)) bytes"

LOG := $(ROOT)/target/k8squantity-test.log
test:
	@mkdir -p $(ROOT)/target
	$(CARGO) test -q --release -p k8squantity -- --nocapture > $(LOG) 2>&1 || { tail -60 $(LOG); exit 1; }
	@grep -oE '(oracle [a-z0-9-]+\.tsv|round trip|total order|beyond the oracle):.*' $(LOG)
	@grep -E '^test result' $(LOG) | awk '{p+=$$4; f+=$$6} END {print "k8squantity: " p " tests passed, " f " failed"}'

ffi:
	@$(CARGO) test -q --release -p k8squantity-ffi > $(ROOT)/target/k8squantity-ffi-test.log 2>&1 \
	  || { cat $(ROOT)/target/k8squantity-ffi-test.log; exit 1; }
	@echo 'k8squantity-ffi: C ABI test ok'
	@if command -v $(NODE) >/dev/null; then \
	  $(NODE) $(ROOT)/crates/k8squantity-ffi/js/test.mjs $(WASM) $(D)/realistic.tsv $(D)/random-r4.tsv \
	    $(D)/exhaustive4.tsv $(D)/boundary.tsv $(D)/fuzz.tsv; \
	else echo 'k8squantity-ffi: node not found, wasm replay skipped'; fi

verify-full: verify oracle relabel fresh

oracle:
	$(R)/oracle/build.sh

relabel: oracle
	@mkdir -p $(TMP)/corpus $(TMP)/labels
	cp $(R)/corpus/realistic.txt $(TMP)/corpus/
	$(PY) -I $(R)/gen_corpus.py $(TMP)/corpus > /dev/null
	$(PY) -I $(R)/label.py $(ORACLE) $(TMP)/corpus $(TMP)/labels $(TMP)/infeasible.tsv
	@for f in $(D)/*.tsv; do cmp -s $$f $(TMP)/labels/$$(basename $$f) \
	  || { echo "k8squantity: $$f differs from a fresh oracle run (oracle drift?)"; exit 1; }; done
	@echo "k8squantity: all $$(ls $(D)/*.tsv | wc -l) label files reproduce byte for byte from apimachinery"

fresh: oracle
	@mkdir -p $(TMP)
	$(CARGO) build -q --release -p k8squantity --bin k8sq
	$(PY) -I $(R)/gen_corpus.py --fresh $(FRESH_SEED) $(FRESH_N) $(TMP)/fresh.txt
	@$(ORACLE) parse < $(TMP)/fresh.txt > $(TMP)/fresh.go
	@$(K8SQ) oracle parse < $(TMP)/fresh.txt > $(TMP)/fresh.rs
	@$(ORACLE) pairs < $(TMP)/fresh.txt.pairs > $(TMP)/fresh-pairs.go
	@$(K8SQ) oracle pairs < $(TMP)/fresh.txt.pairs > $(TMP)/fresh-pairs.rs
	@n=$$(diff $(TMP)/fresh.go $(TMP)/fresh.rs | grep -c '^<' || true); \
	 m=$$(diff $(TMP)/fresh-pairs.go $(TMP)/fresh-pairs.rs | grep -c '^<' || true); \
	 echo "k8squantity fresh: $$(wc -l < $(TMP)/fresh.txt) quantities, $$n mismatches; $$(wc -l < $(TMP)/fresh.txt.pairs) pairs, $$m mismatches (seed $(FRESH_SEED))"; \
	 test $$n -eq 0 -a $$m -eq 0
