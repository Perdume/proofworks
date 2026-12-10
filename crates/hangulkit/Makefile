# hangulkit gates. Run from the repository root as `make verify.hangulkit`, or here as `make verify`.
#
#   make verify       quick gate (no network; about 25 s on 4 vCPU from a cold build):
#     hygiene         no_std + alloc, forbid(unsafe_code), no `unsafe` in src/ (unsafe lives only in
#                     the separate hangulkit-ffi export crate; zero external dependencies is checked
#                     by the root Makefile)
#     nostd, wasm     the library builds without std and for wasm32-unknown-unknown; hangulkit-ffi
#                     builds to hangulkit_ffi.wasm
#     test            cargo test --release:
#                     - spec: every call es-hangul 2.4.0's own spec files make (tests/data/spec-cases.jsonl),
#                       byte for byte, or one of six deliberate differences that tests/common
#                       classifies (D1-D6), each checked for a property of hangulkit's answer
#                     - random: the seeded 9,000-call differential corpus (tests/data/random.jsonl)
#                     - properties: all 11,172 syllables round-trip; 280,000 josa calls deterministic;
#                       number words read back; official-document amount vectors (and the gongmun
#                       crate's, when present); NFD of every scalar equals Node's; random input never
#                       panics
#                     - romaja: the 94 examples of 「국어의 로마자 표기법」, every difference from
#                       es-hangul's answer recorded with its rule
#     ffi             C ABI unit test; include/hangulkit.h regenerated and compared; the C example
#                     built against the static library and run; (if node is installed) every native
#                     answer of the spec and random corpora replayed through the wasm build and
#                     js/hangulkit.mjs
#   make verify-full  verify + oracle drift: fetch the pinned es-hangul packages, source tree and
#                     UnicodeData.txt (research/hangulkit/fetch.sh), re-capture the spec corpus and
#                     re-generate the random corpus and the NFD tables (each must equal the committed
#                     file), the NFD digest from Node, the romanization fixture from a fresh download
#                     of the official page, a fresh FRESH_N-per-function corpus (seed FRESH_SEED)
#                     checked natively and through wasm, and FUZZ rounds of the panic property
SHELL := /bin/bash
CARGO ?= cargo
PY ?= python3
NODE ?= node
CC ?= cc
ROOT := ../..
R := $(ROOT)/research/hangulkit
FFI := $(ROOT)/crates/hangulkit-ffi
D := tests/data
LOG := $(ROOT)/target/hangulkit-test.log
NATIVE := $(ROOT)/target/tmp
WASM := $(ROOT)/target/wasm32-unknown-unknown/release/hangulkit_ffi.wasm
DATA ?= /tmp/hangulkit-data
TMP := /tmp/hangulkit-verify-full
FRESH_N ?= 5000
FRESH_SEED ?= 2
FUZZ ?= 400000

.PHONY: verify verify-full hygiene nostd wasm test ffi header tables fetch spec-check random-check \
	tables-check nfd-check romaja-check fresh fuzz

verify: hygiene nostd wasm test ffi

hygiene:
	@grep -qx '#!\[no_std\]' src/lib.rs || { echo 'hangulkit: src/lib.rs is not #![no_std]'; exit 1; }
	@grep -qx '#!\[forbid(unsafe_code)\]' src/lib.rs || { echo 'hangulkit: missing #![forbid(unsafe_code)]'; exit 1; }
	@if grep -rnwE 'unsafe' src --include=*.rs | grep -v 'forbid(unsafe_code)'; then echo 'hangulkit: unsafe in src/'; exit 1; fi
	@echo 'hangulkit: no_std, forbid(unsafe_code), no unsafe blocks'

nostd:
	$(CARGO) build -q -p hangulkit --lib --no-default-features

wasm:
	$(CARGO) build -q -p hangulkit --lib --no-default-features --target wasm32-unknown-unknown
	$(CARGO) build -q --release -p hangulkit-ffi --target wasm32-unknown-unknown
	@echo "hangulkit: wasm32 no_std build ok; hangulkit_ffi.wasm $$(stat -c %s $(WASM)) bytes"

test:
	@mkdir -p $(ROOT)/target
	$(CARGO) test -q --release -p hangulkit -- --nocapture --test-threads 4 > $(LOG) 2>&1 || { tail -60 $(LOG); exit 1; }
	@grep -oE '(spec|random|properties|romaja|cli): .*' $(LOG)
	@grep -E '^test result' $(LOG) | awk '{p+=$$4; f+=$$6} END {print "hangulkit: " p " tests passed, " f " failed"}'

ffi:
	@$(CARGO) test -q --release -p hangulkit-ffi > $(ROOT)/target/hangulkit-ffi-test.log 2>&1 \
	  || { cat $(ROOT)/target/hangulkit-ffi-test.log; exit 1; }
	@echo 'hangulkit-ffi: C ABI unit test ok'
	@$(PY) -I $(R)/gen_header.py $(FFI)/src/lib.rs | cmp -s - $(FFI)/include/hangulkit.h \
	  || { echo 'hangulkit-ffi: include/hangulkit.h is stale; run `make header`'; exit 1; }
	@echo "hangulkit-ffi: include/hangulkit.h up to date ($$(grep -c '^int' $(FFI)/include/hangulkit.h) functions)"
	@$(CARGO) build -q --release -p hangulkit-ffi
	@$(CC) -std=c11 -Wall -Wextra -Werror -O2 -I$(FFI)/include $(FFI)/c/example.c \
	  $(ROOT)/target/release/libhangulkit_ffi.a -lpthread -ldl -lm -o $(ROOT)/target/hangulkit-c-example
	@$(ROOT)/target/hangulkit-c-example
	@if command -v $(NODE) >/dev/null; then \
	  $(NODE) $(FFI)/js/test.mjs $(WASM) $(NATIVE)/hangulkit-native-spec.jsonl $(NATIVE)/hangulkit-native-random.jsonl \
	    | grep -v 'is not in the wrapper'; test $${PIPESTATUS[0]} -eq 0; \
	else echo 'hangulkit-ffi: node not found, wasm replay skipped'; fi

# Regenerate generated files.
header:
	$(PY) -I $(R)/gen_header.py $(FFI)/src/lib.rs > $(FFI)/include/hangulkit.h

tables: fetch
	$(PY) -I $(R)/gen_tables.py $(DATA) src/tables.rs

verify-full: verify fetch spec-check random-check tables-check nfd-check romaja-check fresh fuzz

fetch:
	$(R)/fetch.sh $(DATA)

spec-check: fetch
	@mkdir -p $(TMP)
	$(NODE) $(R)/capture_spec.mjs $(DATA)/es-hangul-src > $(TMP)/spec-cases.jsonl
	@cmp -s $(TMP)/spec-cases.jsonl $(D)/spec-cases.jsonl || { echo 'hangulkit: spec corpus differs from a fresh capture'; diff $(TMP)/spec-cases.jsonl $(D)/spec-cases.jsonl | head; exit 1; }
	@echo "hangulkit: spec corpus ($$(wc -l < $(D)/spec-cases.jsonl) calls) reproduces byte for byte from es-hangul's specs"

random-check: fetch
	@mkdir -p $(TMP)
	$(NODE) $(R)/random_corpus.mjs $(DATA) 300 1 > $(TMP)/random.jsonl
	@cmp -s $(TMP)/random.jsonl $(D)/random.jsonl || { echo 'hangulkit: random corpus differs from a fresh run'; exit 1; }
	@echo "hangulkit: random corpus ($$(wc -l < $(D)/random.jsonl) calls) reproduces byte for byte from es-hangul"

tables-check: fetch
	@mkdir -p $(TMP)
	$(PY) -I $(R)/gen_tables.py $(DATA) $(TMP)/tables.rs
	@cmp -s $(TMP)/tables.rs src/tables.rs || { echo 'hangulkit: src/tables.rs differs from UnicodeData.txt'; exit 1; }
	@echo 'hangulkit: src/tables.rs reproduces byte for byte from UnicodeData.txt'

nfd-check:
	@got=$$($(NODE) $(R)/nfd_digest.mjs | head -1 | awk '{print $$1}'); want=$$(cat $(D)/nfd-digest.txt); \
	  test "$$got" = "$$want" || { echo "hangulkit: Node's NFD digest $$got, committed $$want"; exit 1; }; \
	  echo "hangulkit: Node's NFD digest equals the committed $$want"

romaja-check: fetch
	@mkdir -p $(TMP)
	curl -sSfL -o $(TMP)/roman_01.html https://korean.go.kr/front_eng/roman/roman_01.do
	$(NODE) $(R)/romaja_official.mjs $(TMP)/roman_01.html $(DATA) > $(TMP)/romaja-official.tsv
	@cmp -s $(TMP)/romaja-official.tsv $(D)/romaja-official.tsv || { echo 'hangulkit: the official examples changed'; diff $(TMP)/romaja-official.tsv $(D)/romaja-official.tsv; exit 1; }
	@echo 'hangulkit: romanization fixture reproduces from the official page'

fresh: fetch
	@mkdir -p $(TMP)
	$(NODE) $(R)/random_corpus.mjs $(DATA) $(FRESH_N) $(FRESH_SEED) > $(TMP)/fresh.jsonl
	@HANGULKIT_CORPUS=$(TMP)/fresh.jsonl $(CARGO) test -q --release -p hangulkit --test random -- --nocapture 2>&1 \
	  | grep -oE 'fresh: .*|panicked.*|FAILED.*'; test $${PIPESTATUS[0]} -eq 0
	@$(CARGO) build -q --release -p hangulkit-ffi --target wasm32-unknown-unknown
	@$(NODE) $(FFI)/js/test.mjs $(WASM) $(NATIVE)/hangulkit-native-fresh.jsonl | grep -v 'is not in the wrapper'; test $${PIPESTATUS[0]} -eq 0

fuzz:
	@HANGULKIT_FUZZ=$(FUZZ) $(CARGO) test -q --release -p hangulkit --test properties nothing_panics -- --nocapture 2>&1 \
	  | grep -oE 'properties: .*|panicked.*|FAILED.*'; test $${PIPESTATUS[0]} -eq 0
