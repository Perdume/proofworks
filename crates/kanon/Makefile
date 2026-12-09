# kanon gate. Run from the repository root as `make verify.kanon`, or here as
# `make verify`.
#
# verify (quick, no network; about 40 s cold, 20 s warm on 4 vCPU):
#   hygiene   no_std + alloc, forbid(unsafe_code), no `unsafe` in src/
#   nostd     the library builds without std
#   wasm      the library builds for wasm32-unknown-unknown
#   test      cargo test --release:
#             - regions: 489 spellings of Korean places (official and short 시도
#               names, 종로구(서울), 5- and 10-digit codes, road addresses, 일반구,
#               abolished names and the 2026 changes) read as the 시군구 the
#               official 법정동코드 list gives, and the ambiguous ones left unread;
#               11,000 pieces of them (prefixes, suffixes, words) read without a panic
#             - search: minimal passing nodes and their figures = brute force over
#               every node (k, l, suppression, column limits, blanks, unread values)
#             - rollup: 1,000 random nodes of the 8-column lattice, each rolled up
#               from a smaller cached table = the rows regrouped from their texts
#             - perf: 100,000 people x 8 quasi-identifiers <= 10 s, 10,000 x 4 <= 0.5 s
#             - cli: exit codes, the JSON line, --apply (delete, star), refused files
#   oracle    with python3 + numpy: research/kanon/gen.py makes P34-shaped people
#             with a fresh seed (10,000 x 4 columns, 5,000 x 8) and oracle.py
#             checks the CLI's minimal nodes, suppressed rows, classes and risk
#             against a brute force over the whole lattice computed from what each
#             person really is (12 + 2 settings); tests/data/people300.csv = gen.py
#
# verify-full (about 2 min; node for the wasm timing, network for the region list):
#   oracle-full  54 settings on 4 columns (k 2/5/10 x l -/2/3 x 0/1/5 % x limits)
#                and 4 on 8 columns with 20,000 people
#   wasmbench    the search compiled to wasm32 in node: 100,000 x 8 <= 30 s
#   regions      the 시군구 table and the spellings rebuilt from the official
#                법정동코드 file (KANON_BJD=path, or downloaded by fetch_bjd.py)

SHELL := /bin/bash
CARGO ?= cargo
PY ?= python3
ROOT := ../..
R := $(ROOT)/research/kanon
T := $(ROOT)/target/kanon-gate
BIN := $(ROOT)/target/release/kanon
WASM := $(ROOT)/target/wasmbench/wasm32-unknown-unknown/release/kanon_wasmbench.wasm

.PHONY: verify verify-full hygiene nostd wasm test oracle oracle-full wasmbench regions

verify: hygiene nostd wasm test oracle

hygiene:
	@grep -qx '#!\[no_std\]' src/lib.rs || { echo 'kanon: src/lib.rs is not #![no_std]'; exit 1; }
	@grep -qx '#!\[forbid(unsafe_code)\]' src/lib.rs || { echo 'kanon: missing #![forbid(unsafe_code)]'; exit 1; }
	@if grep -rnw unsafe src --include=*.rs | grep -v 'forbid(unsafe_code)'; then echo 'kanon: unsafe in src/'; exit 1; fi
	@if grep -n 'path *=' Cargo.toml; then echo 'kanon: the engine must not depend on other crates'; exit 1; fi
	@echo 'kanon: no_std, forbid(unsafe_code), no unsafe blocks, no path dependencies'

nostd:
	$(CARGO) build -q -p kanon --lib --no-default-features

wasm:
	$(CARGO) build -q -p kanon --lib --no-default-features --target wasm32-unknown-unknown
	@echo 'kanon: wasm32-unknown-unknown no_std build ok'

test:
	@mkdir -p $(T)
	$(CARGO) test -q --release -p kanon -- --nocapture --test-threads 4 > $(T)/test.log 2>&1 || { tail -60 $(T)/test.log; exit 1; }
	@sed -nE 's/^\.*((regions|search|rollup|perf|cli): .*)/\1/p' $(T)/test.log

oracle:
	@if ! $(PY) -c 'import numpy' 2>/dev/null; then echo 'kanon: python3 + numpy not found: oracle skipped'; exit 0; fi; \
	set -e; rm -rf $(T)/q && mkdir -p $(T)/q; \
	$(CARGO) build -q --release -p kanon; \
	seed=$$RANDOM$$RANDOM; \
	$(PY) -I $(R)/gen.py $(T)/q 10000 --seed $$seed > /dev/null; \
	$(PY) -I $(R)/gen.py $(T)/q/extra 5000 --extra --seed $$seed > /dev/null; \
	echo "kanon oracle: seed $$seed (research/kanon/gen.py)"; \
	$(PY) -I $(R)/oracle.py $(BIN) $(T)/q quick; \
	$(PY) -I $(R)/gen.py $(T)/p300 300 > /dev/null; \
	cmp -s $(T)/p300/records.csv tests/data/people300.csv || { echo 'kanon: tests/data/people300.csv drifted from gen.py (300 people, seed 34)'; exit 1; }

verify-full: verify oracle-full wasmbench regions

oracle-full:
	@set -e; rm -rf $(T)/f && mkdir -p $(T)/f; \
	$(CARGO) build -q --release -p kanon; \
	$(PY) -I $(R)/gen.py $(T)/f 10000 > /dev/null; \
	$(PY) -I $(R)/gen.py $(T)/f/extra 20000 --extra > /dev/null; \
	$(PY) -I $(R)/oracle.py $(BIN) $(T)/f full

wasmbench:
	@command -v node >/dev/null || { echo 'kanon: verify-full needs node for the wasm timing'; exit 1; }
	CARGO_TARGET_DIR=$(abspath $(ROOT))/target/wasmbench $(CARGO) build -q --release \
	  --manifest-path $(R)/wasmbench/Cargo.toml --target wasm32-unknown-unknown
	@set -e; mkdir -p $(T); \
	[ -s $(T)/w/records.csv ] || $(PY) -I $(R)/gen.py $(T)/w 100000 --extra > /dev/null; \
	node $(R)/wasmbench/bench.mjs $(WASM) $(T)/w/records.csv 5 0 30; \
	node $(R)/wasmbench/bench.mjs $(WASM) $(T)/w/records.csv 5 2 30

regions:
	@set -e; mkdir -p $(T)/bjd; bjd="$${KANON_BJD:-}"; \
	if [ -z "$$bjd" ]; then \
	  bjd=$(T)/bjd/bjd.csv; \
	  [ -s $$bjd ] || (cd /tmp && $(PY) -I $(abspath $(R))/fetch_bjd.py $(abspath $(T))/bjd/bjd.csv) || \
	    { echo 'kanon: could not download the 법정동코드 list (set KANON_BJD=path): regions check SKIPPED'; exit 0; }; \
	fi; \
	$(PY) -I $(R)/mk_regions.py $$bjd --check src/region_table.rs; \
	$(PY) -I $(R)/mk_spellings.py $$bjd --check tests/data/regions.tsv
