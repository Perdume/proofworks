# hanenc gates. Run from the repository root as `make verify.hanenc`, or here as `make verify`.
#
#   make verify       quick gate (no network, about 30 s on 4 vCPU from a cold build):
#     hygiene         no_std, forbid(unsafe_code), no `unsafe` in src/
#                     (zero external dependencies is checked by the root Makefile)
#     nostd, wasm     the library builds without std, and for wasm32-unknown-unknown
#     test            cargo test --release:
#                     - tables: CP949 decode of all 32,256 two-byte sequences and all 256 single
#                       bytes, CP949 encode of all 1,112,064 scalar values, CP437 decode, and
#                       NFC/NFD/NFKC/NFKD of every scalar value, each equal to the recorded
#                       digest of the reference (tests/data/digests.tsv: WHATWG index-euc-kr =
#                       Chromium TextDecoder, Microsoft CP437.TXT, Node ICU 78 = Unicode 17)
#                     - normalization: NormalizationTest-17.0.0 parts 0 and 2-5 (2,948 lines)
#                     - codecs: CP949 fallbacks report every replaced run, WHATWG error
#                       handling, UTF-8 lossy = std, UTF-16 surrogates
#                     - detect: generated Korean corpus 100% at every length for UTF-8 and
#                       CP949 (UTF-16 without BOM from 3 words), mixed and damaged files,
#                       50,000 random inputs without panic, throughput
#                     - winname, cli
#   make verify-full  verify + oracles re-run from the pinned sources (downloads once into
#                     /tmp/hanenc-data): digests recomputed from WHATWG index, Chromium,
#                     Node ICU, cross-checked with Microsoft CP949.TXT and Python cp949/cp437
#                     (oracle drift fails); the whole NormalizationTest-17.0.0 (20,034 lines and
#                     every unlisted scalar invariant); tables and test data regenerated and
#                     diffed byte for byte
#   make tables       regenerate src/tables and tests/data from the pinned sources
SHELL := /bin/bash
CARGO ?= cargo
PY ?= python3
ROOT := ../..
R := $(ROOT)/research/hanenc
DATA ?= /tmp/hanenc-data
LOG := $(ROOT)/target/hanenc-test.log

.PHONY: verify verify-full hygiene nostd wasm test oracle normalization-full tables tables-check

verify: hygiene nostd wasm test

hygiene:
	@grep -qx '#!\[no_std\]' src/lib.rs || { echo 'hanenc: src/lib.rs is not #![no_std]'; exit 1; }
	@grep -qx '#!\[forbid(unsafe_code)\]' src/lib.rs || { echo 'hanenc: missing #![forbid(unsafe_code)]'; exit 1; }
	@if grep -rnwE 'unsafe' src --include=*.rs | grep -v 'forbid(unsafe_code)'; then echo 'hanenc: unsafe in src/'; exit 1; fi
	@echo 'hanenc: no_std, forbid(unsafe_code), no unsafe blocks'

nostd:
	$(CARGO) build -q -p hanenc --lib --no-default-features

wasm:
	$(CARGO) build -q -p hanenc --lib --no-default-features --target wasm32-unknown-unknown
	@echo 'hanenc: wasm32-unknown-unknown no_std build ok'

test:
	@mkdir -p $(ROOT)/target
	$(CARGO) test -q --release -p hanenc -- --nocapture --test-threads 4 > $(LOG) 2>&1 || { tail -60 $(LOG); exit 1; }
	@grep -oE '^\.*(tables|normalization|codecs|detect|winname):.*' $(LOG) | sed 's/^\.*//'
	@grep -E '^test result' $(LOG) | awk '{p+=$$4; f+=$$6} END {print "hanenc: " p " tests passed, " f " failed"}'

verify-full: verify oracle normalization-full tables-check

oracle:
	$(R)/fetch.sh $(DATA)
	$(PY) $(R)/oracle.py $(DATA) --check tests/data/digests.tsv

normalization-full:
	$(R)/fetch.sh $(DATA) > /dev/null
	HANENC_DATA=$(DATA) $(CARGO) test -q --release -p hanenc --test normalization -- --nocapture 2>&1 | grep -oE 'normalization: full.*'

tables:
	$(R)/fetch.sh $(DATA)
	$(PY) $(R)/gen_tables.py $(DATA) src/tables
	$(PY) $(R)/make_test_data.py $(DATA) tests/data

tables-check:
	$(R)/fetch.sh $(DATA) > /dev/null
	@rm -rf /tmp/hanenc-regen && mkdir -p /tmp/hanenc-regen/tables /tmp/hanenc-regen/data
	@$(PY) $(R)/gen_tables.py $(DATA) /tmp/hanenc-regen/tables > /dev/null
	@$(PY) $(R)/make_test_data.py $(DATA) /tmp/hanenc-regen/data > /dev/null
	@for f in cp949.rs cp437.rs norm.rs; do cmp -s /tmp/hanenc-regen/tables/$$f src/tables/$$f || { echo "tables-check: src/tables/$$f differs"; exit 1; }; done
	@cmp -s /tmp/hanenc-regen/data/NormalizationTest-17.0.0-no-part1.txt tests/data/NormalizationTest-17.0.0-no-part1.txt || { echo 'tables-check: test data differs'; exit 1; }
	@echo 'tables-check: src/tables and tests/data are byte-identical to a fresh generation from the pinned sources'
