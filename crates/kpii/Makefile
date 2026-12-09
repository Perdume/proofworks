# kpii gate. Run from the repository root as `make verify.kpii`, or here as
# `make verify`.
#
# verify (quick, no network; about 30 s on 4 vCPU from a cold build):
#   hygiene    no_std + alloc, forbid(unsafe_code), no `unsafe` in src/
#              (zero external dependencies is checked by the root Makefile)
#   wasm       the library builds for wasm32-unknown-unknown without std
#   test       cargo test --release:
#              - recall: 100% on 30,000 synthetic documents over 15 classes
#                (check digits valid; resident numbers since 2020-10 too)
#              - false alarms: 62,000 look-alikes (880 barcodes, ISBNs, tracking
#                and order numbers, dates, amounts, business numbers, random digits,
#                service numbers, versions, times, MACs, honorific nouns) at or below
#                the exact ceilings in tests/data/fp-limits.tsv; baseline against
#                the simple patterns other tools use
#              - roundtrip: restore(mask(x)) == x on 100,000 random documents, also
#                after tokens are rewritten the way chat assistants rewrite them
#              - oracle: check digits and dates agree with research/kpii/checkdigits.py
#              - documented: display-limit shapes, csv headers, cli
#              - robustness: 300,000 random texts, linear time on adversarial input
#              - throughput: native scan speed
#
# verify-full (needs python3): oracle drift (re-derive checkdigits.tsv and diff),
# a million-document round trip.

SHELL := /bin/bash
CARGO ?= cargo
ROOT := ../..
R := $(ROOT)/research/kpii

.PHONY: verify verify-full hygiene wasm test oracle-drift deep

verify: hygiene wasm test

hygiene:
	@grep -qx '#!\[no_std\]' src/lib.rs || { echo 'kpii: src/lib.rs is not #![no_std]'; exit 1; }
	@grep -qx '#!\[forbid(unsafe_code)\]' src/lib.rs || { echo 'kpii: missing #![forbid(unsafe_code)]'; exit 1; }
	@! grep -rnw unsafe src --include=*.rs || { echo 'kpii: unsafe in src/'; exit 1; }
	@echo 'kpii: no_std, forbid(unsafe_code), no unsafe blocks'

wasm:
	$(CARGO) build -q -p kpii --lib --no-default-features --target wasm32-unknown-unknown
	@echo 'kpii: wasm32-unknown-unknown no_std build ok'

LOG := $(ROOT)/target/kpii-test.log
test:
	@mkdir -p $(ROOT)/target
	$(CARGO) test -q --release -p kpii -- --nocapture --test-threads 4 > $(LOG) 2>&1 || { tail -60 $(LOG); exit 1; }
	@grep -oE '(recall|false alarms by kind|baseline|roundtrip|oracle|documented|csv|cli|robustness|linear time|throughput):.*' $(LOG)

verify-full: verify oracle-drift deep

oracle-drift:
	@python3 -I $(R)/checkdigits.py | diff -q - tests/data/checkdigits.tsv >/dev/null || { echo 'kpii: checkdigits.tsv drifted from research/kpii/checkdigits.py'; exit 1; }
	@echo 'kpii: python check-digit oracle re-derived, no drift'

deep:
	KPII_DOCS=1000000 $(CARGO) test -q --release -p kpii --test roundtrip -- --nocapture 2>&1 | grep -E 'roundtrip:|panicked'
