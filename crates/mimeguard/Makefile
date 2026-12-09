# mimeguard gates (candidates/CANDIDATES-7.md §4). Run from the repository root as
# `make verify.mimeguard`, or here as `make verify`.
#
# verify (quick, no network, no runtimes; ~25 s on 4 vCPU from a cold build):
#   hygiene   no_std + alloc, forbid(unsafe_code), no `unsafe` in src/
#             (zero external dependencies is checked by the root Makefile)
#   wasm      the library builds for wasm32-unknown-unknown without std
#   test      cargo test --release:
#             - WPT: 958/958 mime-types serializations (string and bytes),
#               41 encodings, 77 minimized types, 20/20 Fetch header lists,
#               228 Encoding Standard labels (table vs encodings.json)
#             - models: Go and Python models equal the real runtimes on all
#               10,309 recorded values (tests/data/oracle-record.tsv); Node
#               util.MIMEType equals WHATWG-with-the-v22-quirk on all of them
#             - guard G1-G5: findings from the real runtimes == analyze();
#               strict values read identically by real Go/Python/Node; all
#               values with a real disagreement refused; canonical and repair
#               outputs recorded and strict; strict grammar theorem over
#               885,552 enumerated values
#             - fuzz: parser, split and extract == step-by-step reference on
#               all 1,948,717 byte strings of length <= 6 over 11 bytes and
#               600,000 random values; strict/canonical/repair invariants
#             - cli and doc tests
#
# verify-full (needs go, python3, node; the record was made with Go 1.24.7,
# CPython 3.13.18, Node 22.23.5):
#   oracles   rebuild the record with the real runtimes and require it byte
#             for byte (detects runtime drift and corpus drift)
#   tables    regenerate the encoding label table and the Python codec table
#             and require them unchanged
#   fuzz      MIMEGUARD_FULL=1: length <= 7 exhaustive (21.4M values), 3M random

SHELL := /bin/bash
CARGO ?= cargo
PY ?= python3
ROOT := ../..
R := $(ROOT)/research/mimeguard
LOG := $(ROOT)/target/mimeguard-test.log
OUT := $(ROOT)/target/mimeguard-oracles

.PHONY: verify verify-full hygiene wasm test oracles tables fuzz-full

verify: hygiene wasm test
	@echo "mimeguard: all quick gates passed"

hygiene:
	@grep -qx '#!\[no_std\]' src/lib.rs || { echo 'mimeguard: src/lib.rs is not #![no_std]'; exit 1; }
	@grep -qx '#!\[forbid(unsafe_code)\]' src/lib.rs || { echo 'mimeguard: missing #![forbid(unsafe_code)]'; exit 1; }
	@! grep -rnw unsafe src --include=*.rs | grep -v 'forbid(unsafe_code)' || { echo 'mimeguard: unsafe in src/'; exit 1; }
	@echo 'mimeguard: no_std, forbid(unsafe_code), no unsafe blocks'

wasm:
	$(CARGO) build -q -p mimeguard --lib --no-default-features --target wasm32-unknown-unknown
	@echo 'mimeguard: wasm32-unknown-unknown no_std build ok'

test:
	@mkdir -p $(ROOT)/target
	$(CARGO) test -q --release -p mimeguard -- --nocapture > $(LOG) 2>&1 || { tail -60 $(LOG); exit 1; }
	@grep -oE '(WPT|Encoding Standard|oracle record|G[1-5] |fuzz:).*' $(LOG)
	@grep -E '^test result' $(LOG) | awk '{p+=$$4; f+=$$6} END {print "mimeguard: " p " tests passed, " f " failed"}'

verify-full: verify oracles tables fuzz-full

oracles:
	@mkdir -p $(OUT)
	$(R)/oracles.sh $(OUT)/record.tsv
	@tail -n +3 $(OUT)/record.tsv > $(OUT)/new.tsv
	@tail -n +3 tests/data/oracle-record.tsv > $(OUT)/old.tsv
	@cmp -s $(OUT)/new.tsv $(OUT)/old.tsv \
	  || { echo 'mimeguard: runtime results differ from tests/data/oracle-record.tsv (runtime or corpus drift)'; head -2 $(OUT)/record.tsv; diff $(OUT)/new.tsv $(OUT)/old.tsv | head; exit 1; }
	@echo "mimeguard: Go, Python and Node reproduce all $$(wc -l < $(OUT)/old.tsv) recorded results byte for byte"

tables:
	@mkdir -p $(OUT)
	$(PY) $(R)/gen_encoding_table.py > $(OUT)/encoding_table.rs
	@cmp -s $(OUT)/encoding_table.rs src/encoding_table.rs || { echo 'mimeguard: src/encoding_table.rs is stale'; exit 1; }
	$(PY) -I $(R)/gen_python_codecs.py > $(OUT)/python_codecs.rs 2> /dev/null
	@tail -n +2 $(OUT)/python_codecs.rs > $(OUT)/codecs.new
	@tail -n +2 src/python_codecs.rs > $(OUT)/codecs.old
	@cmp -s $(OUT)/codecs.new $(OUT)/codecs.old || { echo 'mimeguard: src/python_codecs.rs differs from this Python'; exit 1; }
	@echo 'mimeguard: encoding label table and Python codec table regenerate unchanged'

fuzz-full:
	MIMEGUARD_FULL=1 $(CARGO) test -q --release -p mimeguard --test fuzz -- --nocapture 2>&1 | grep -oE 'fuzz:.*|^test result.*'
