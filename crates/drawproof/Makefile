# drawproof gates. Run from the repository root as `make verify.drawproof`, or here as `make verify`.
#
#   make verify       quick gate (no network, no Python; about 30 s on 4 vCPU from a cold build):
#     hygiene         no_std, forbid(unsafe_code), no `unsafe` in src/
#                     (zero external dependencies is checked by the root Makefile)
#     nostd, wasm     the library builds without std, and for wasm32-unknown-unknown
#     test            cargo test --release:
#                     - sha256: FIPS 180-2 / NIST CAVP vectors; 100,000 random inputs equal to
#                       Python hashlib (tests/data/sha256-100k.txt)
#                     - nfc: 100,000 random strings equal to Python unicodedata 15.1.0
#                     - oracle: 10,000 random draws (every kind and public value format, messy
#                       rosters) byte-identical to the Python reference implementation
#                     - bias: rejection rule exact; chi-square on the SHA-256 stream for every
#                       n in 2..1000 (15 million draws) with uniform p-values; every order of
#                       2..6 entries equally likely; control: `byte % 100` is caught
#                     - vectors: SPEC.md's examples and stream trace made byte for byte
#                     - tamper: changed name, seed digit, secret, public value, title, swapped
#                       result lines all refused; transport damage repaired; 25,000 fuzzed
#                       records without a panic or a false accept
#                     - cli, perf (100,000-entry draw), unit and doc tests
#   make verify-full  verify + every corpus re-derived by Python (oracle drift), the NFC tables
#                     re-derived from unicodedata, SPEC.md vectors re-made by the Python
#                     reference, fresh corpora (seed 2) compared case by case, the Python
#                     reference verifying CLI records, and a 1,000,000-entry draw
SHELL := /bin/bash
CARGO ?= cargo
PY ?= python3 -I
ROOT := ../..
R := $(ROOT)/research/drawproof
LOG := $(ROOT)/target/drawproof-test.log
DP_TMP ?= /tmp/drawproof-full

.PHONY: verify verify-full hygiene nostd wasm test drift fresh crosscheck perf-big

verify: hygiene nostd wasm test

hygiene:
	@grep -qx '#!\[no_std\]' src/lib.rs || { echo 'drawproof: src/lib.rs is not #![no_std]'; exit 1; }
	@grep -qx '#!\[forbid(unsafe_code)\]' src/lib.rs || { echo 'drawproof: missing #![forbid(unsafe_code)]'; exit 1; }
	@if grep -rnwE 'unsafe' src --include=*.rs | grep -v 'forbid(unsafe_code)'; then echo 'drawproof: unsafe in src/'; exit 1; fi
	@echo 'drawproof: no_std, forbid(unsafe_code), no unsafe blocks'

nostd:
	$(CARGO) build -q -p drawproof --lib --no-default-features

wasm:
	$(CARGO) build -q -p drawproof --lib --no-default-features --target wasm32-unknown-unknown
	@echo 'drawproof: wasm32-unknown-unknown no_std build ok'

test:
	@mkdir -p $(ROOT)/target
	$(CARGO) test -q --release -p drawproof -- --nocapture --test-threads 4 > $(LOG) 2>&1 || { tail -60 $(LOG); exit 1; }
	@grep -oE '(sha256|nfc|oracle|bias|vectors|tamper|fuzz|cli|perf): .*' $(LOG)
	@grep -E '^test result' $(LOG) | awk '{p+=$$4; f+=$$6} END {print "drawproof: " p " tests passed, " f " failed"}'

verify-full: verify drift fresh crosscheck perf-big

drift:
	$(PY) $(R)/oracle.py check tests/data
	$(PY) $(R)/gen_tables.py --check src/nfc_tables.rs
	$(PY) $(R)/vectors.py --check SPEC.md

fresh:
	@mkdir -p $(DP_TMP)
	$(PY) $(R)/oracle.py sha256 --cases 100000 --seed 2 --per-case > $(DP_TMP)/sha.txt
	$(PY) $(R)/oracle.py draws --cases 10000 --seed 2 --per-case > $(DP_TMP)/draws.txt
	@DRAWPROOF_SHA_FRESH=$(DP_TMP)/sha.txt DRAWPROOF_DRAWS_FRESH=$(DP_TMP)/draws.txt \
	  $(CARGO) test -q --release -p drawproof --test sha256 --test oracle -- --nocapture fresh 2>&1 \
	  | grep -E '(sha256|oracle): .*fresh|panicked|FAILED' ; test $${PIPESTATUS[0]} -eq 0

crosscheck:
	@mkdir -p $(DP_TMP)
	$(CARGO) build -q --release -p drawproof
	@set -e; B=$(abspath $(ROOT))/target/release/drawproof; cd $(DP_TMP); \
	  printf '김민수\n이서연\n박지훈\n최유진\n정하은\n강도윤\n' > roster.txt; \
	  printf 'B1-01\nB1-02\nB1-03\n' > slots.txt; S=$$($$B secret); n=0; \
	  for kind in '--order' '--pick 2' '--groups 3' '--tier 1 1등' '--assign slots.txt'; do \
	    set -- $$kind; \
	    if [ "$$1" = --tier ]; then $$B announce --title 'cross check' --roster roster.txt --secret $$S --tier "$$2 $$3" --beacon 'lotto' > ann.txt 2>/dev/null; \
	    else $$B announce --title 'cross check' --roster roster.txt --secret $$S $$kind --beacon 'lotto' > ann.txt 2>/dev/null; fi; \
	    $$B draw ann.txt --roster roster.txt --slots slots.txt --secret $$S --beacon-value '7, 13 + 21' > rec.txt 2>/dev/null \
	      || $$B draw ann.txt --roster roster.txt --secret $$S --beacon-value '7, 13 + 21' > rec.txt; \
	    $(PY) $(abspath $(R))/drawproof_ref.py verify rec.txt > /dev/null; n=$$((n+1)); \
	  done; echo "crosscheck: $$n CLI records (every kind) verified by the Python reference"

perf-big:
	@DRAWPROOF_PERF_BIG=1 $(CARGO) test -q --release -p drawproof --test perf draw_1m -- --nocapture 2>&1 | grep -E 'perf: |panicked|FAILED' ; test $${PIPESTATUS[0]} -eq 0
