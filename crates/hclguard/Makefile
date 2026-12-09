# hclguard gate. Run from the repository root as `make verify.hclguard`,
# or here as `make verify`.
#
# verify (offline, no Go; about 40 s cold on 4 vCPU, a few seconds warm):
#   hygiene   no_std + alloc, forbid(unsafe_code), no `unsafe` anywhere in src/
#             (zero external dependencies is checked by the root Makefile)
#   wasm      the library builds for wasm32-unknown-unknown without std
#   test      cargo test --release:
#             - differential: 17,681 recorded documents in five families
#               (c1500 = the CANDIDATES-4 corpus, regress, heredoc 10k,
#               parse 3k, eval 3k): tokens, syntax tree or rejection, and
#               evaluated values identical to hashicorp/hcl v2.25.0 + go-cty
#               v1.19.0 (FNV-1a hashes in tests/data/*.labels)
#             - lint: the Checkov bypass files (tests/bypass) are flagged and
#               fixed value-for-value, rule fixtures, fix on every corpus doc
#             - robustness: mutated corpus without a panic, 100,000-deep
#               nesting on a 512 KiB stack, near-linear time
#
# verify-full (needs go and network; python3 + pip for checkov):
#   oracles   build the hashicorp/hcl oracle (research/hclguard/oracle)
#   drift     re-record every label with the live oracle; must equal tests/data
#   fresh     FRESH_N new documents per generator from unrecorded seeds
#             (lex, parse, mutate, eval, heredoc) plus math/big and x/text
#             NFC cases: 0 mismatches
#   checkov   Checkov 3.4.14 end to end on tests/bypass (11 failed checks ->
#             0 with one valid line -> 11 after `hclguard fix`), and its HCL
#             parser on the c1500 corpus: every Terraform-valid file it
#             cannot read is flagged by hclguard and readable after fix

SHELL := /bin/bash
CARGO ?= cargo
PY ?= python3
ROOT := ../..
R := $(ROOT)/research/hclguard
ORACLE := $(R)/oracle/bin/hclo
FRESH_SEED ?= 3000000
FRESH_N ?= 20000
CHECKOV_VENV ?= /tmp/hclguard-checkov

.PHONY: verify verify-full hygiene wasm test oracles tools drift fresh checkov

verify: hygiene wasm test

hygiene:
	@grep -qx '#!\[no_std\]' src/lib.rs || { echo 'hclguard: src/lib.rs is not #![no_std]'; exit 1; }
	@grep -qx '#!\[forbid(unsafe_code)\]' src/lib.rs || { echo 'hclguard: missing #![forbid(unsafe_code)]'; exit 1; }
	@! grep -rnw unsafe src --include=*.rs | grep -v 'forbid(unsafe_code)' || { echo 'hclguard: unsafe in src/'; exit 1; }
	@echo 'hclguard: no_std, forbid(unsafe_code), no unsafe blocks'

wasm:
	$(CARGO) build -q -p hclguard --lib --no-default-features --target wasm32-unknown-unknown
	@echo 'hclguard: wasm32-unknown-unknown no_std build ok'

LOG := $(ROOT)/target/hclguard-test.log
test:
	@mkdir -p $(ROOT)/target
	$(CARGO) test -q --release -p hclguard -- --nocapture > $(LOG) 2>&1 || { tail -60 $(LOG); exit 1; }
	@grep -oE '(differential [a-z0-9]+|bypass regression|rule fixtures|fix|robustness|stack safety|linear time):.*' $(LOG)

verify-full: verify oracles drift fresh checkov

oracles:
	$(R)/oracle/build.sh

tools:
	$(CARGO) build -q --release -p hclguard --examples --bins

drift: tools
	@set -e; d=$$(mktemp -d /tmp/hclguard-drift.XXXXXX); $(PY) $(R)/record.py $$d --oracle $(ORACLE) > /dev/null; \
	diff -rq $$d tests/data || { echo 'hclguard: live hashicorp/hcl labels differ from tests/data (oracle drift?)'; exit 1; }; \
	rm -r $$d; echo 'hclguard: every recorded label reproduces with the live hashicorp/hcl oracle'

F := /tmp/hclguard-fresh
fresh: tools
	@set -e; mkdir -p $(F); \
	$(PY) $(R)/gen_lex.py $(FRESH_SEED) $(FRESH_N) > $(F)/lex.hex; \
	$(PY) $(R)/gen_hcl.py $$(($(FRESH_SEED)+1)) $(FRESH_N) > $(F)/parse.hex; \
	$(PY) $(R)/gen_hcl.py $$(($(FRESH_SEED)+2)) $(FRESH_N) --mutate 0.3 > $(F)/mutate.hex; \
	$(PY) $(R)/gen_eval.py $$(($(FRESH_SEED)+3)) $(FRESH_N) > $(F)/eval.hex; \
	$(PY) $(R)/gen_heredoc.py $$(($(FRESH_SEED)+4)) $(FRESH_N) > $(F)/heredoc.hex; \
	for k in lex parse mutate eval heredoc; do \
	  printf 'fresh %-8s ' $$k; $(PY) $(R)/diff.py $(F)/$$k.hex --oracle $(ORACLE) --show 3 | tail -4; \
	done; \
	$(PY) $(R)/gen_num.py $$(($(FRESH_SEED)+5)) $(FRESH_N) > $(F)/num.txt; \
	$(R)/oracle/bin/numo < $(F)/num.txt > $(F)/num.go; \
	$(ROOT)/target/release/examples/numcheck < $(F)/num.txt > $(F)/num.rs; \
	cmp -s $(F)/num.go $(F)/num.rs || { echo 'fresh math/big: MISMATCH'; diff $(F)/num.go $(F)/num.rs | head; exit 1; }; \
	echo "fresh math/big $$(wc -l < $(F)/num.txt) operations identical to Go math/big.Float"; \
	$(PY) $(R)/gen_nfc.py $$(($(FRESH_SEED)+6)) $(FRESH_N) > $(F)/nfc.hex; \
	$(R)/oracle/bin/nfco < $(F)/nfc.hex > $(F)/nfc.go; \
	$(ROOT)/target/release/examples/nfccheck < $(F)/nfc.hex > $(F)/nfc.rs; \
	cmp -s $(F)/nfc.go $(F)/nfc.rs || { echo 'fresh NFC: MISMATCH'; exit 1; }; \
	echo "fresh NFC     $$(wc -l < $(F)/nfc.hex) strings identical to golang.org/x/text NFC"

checkov: tools
	@set -e; \
	if [ ! -x $(CHECKOV_VENV)/bin/checkov ] || ! $(CHECKOV_VENV)/bin/checkov --version 2>/dev/null | grep -qx '3.4.14'; then \
	  $(PY) -m venv $(CHECKOV_VENV) && $(CHECKOV_VENV)/bin/pip install -q checkov==3.4.14; \
	fi; \
	$(PY) $(R)/checkov/check.py $(CHECKOV_VENV)/bin/checkov $(ROOT)/target/release/hclguard tests/bypass; \
	$(PY) $(R)/lint_eval.py "$$(echo $(CHECKOV_VENV)/lib/python3*/site-packages)" c1500
