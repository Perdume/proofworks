# multiguard gate. Run from the repository root as `make verify.multiguard`, or
# here as `make verify`.
#
# verify (quick, no network, no parsers; about 40 s on 4 vCPU from a cold
# build, under 15 s warm):
#   hygiene   no_std + alloc, forbid(unsafe_code), no `unsafe` anywhere in src/
#             (zero external dependencies is checked by the root Makefile)
#   wasm      the library builds for wasm32-unknown-unknown without std
#   test      cargo test --release: unit tests; the ambiguity corpus (a witness
#             per rule); the FINDINGS.md reproducers (each rejected with its
#             rule); the real corpus (52 requests from 10 producers); the
#             soundness replay (32,248 requests vs. the recorded readings of 11
#             parsers, per target); 1,000,000 mutated inputs without a panic;
#             re-encoding round trips; linear time; filename sanitizer property
#
# verify-full (needs go, cargo, node + npm, python 3 + venv, ruby + gem, php;
# network on the first oracle setup):
#   oracles   install the pinned parsers (research/multiguard/oracles/setup.sh)
#   findings  every FINDINGS.md reproducer still splits the parsers as recorded,
#             one request still kills a formidable server, same-name files still
#             come back shuffled
#   record    re-run all 11 parsers over the recorded 32,248 requests and require
#             line-identical readings (detects parser drift; about 90 s)
#   fresh     FRESH_N random + 3/10 FRESH_N well-formed requests from seeds never
#             recorded: 0 per-target violations (20,000 by default, about 90 s)

SHELL := /bin/bash
CARGO ?= cargo
PY ?= python3
ROOT := ../..
R := $(ROOT)/research/multiguard
FRESH_SEED ?= 1000000
FRESH_N ?= 20000

.PHONY: verify verify-full hygiene wasm test oracles findings record fresh

verify: hygiene wasm test

hygiene:
	@grep -qx '#!\[no_std\]' src/lib.rs || { echo 'multiguard: src/lib.rs is not #![no_std]'; exit 1; }
	@grep -qx '#!\[forbid(unsafe_code)\]' src/lib.rs || { echo 'multiguard: missing #![forbid(unsafe_code)]'; exit 1; }
	@! grep -rnE '\bunsafe[[:space:]]*(\{|fn|impl|trait|extern)' src --include=*.rs || { echo 'multiguard: unsafe in src/'; exit 1; }
	@echo 'multiguard: no_std, forbid(unsafe_code), no unsafe blocks'

wasm:
	$(CARGO) build -q -p multiguard --lib --no-default-features --target wasm32-unknown-unknown
	@echo 'multiguard: wasm32-unknown-unknown no_std build ok'

LOG := $(ROOT)/target/multiguard-test.log
test:
	@mkdir -p $(ROOT)/target
	$(CARGO) test -q --release -p multiguard -- --nocapture > $(LOG) 2>&1 || { tail -60 $(LOG); exit 1; }
	@grep -oE '(ambiguity corpus|findings|real corpus|soundness replay|robustness|linear time|filename sanitizer):.*' $(LOG)

verify-full: verify oracles findings record fresh

oracles:
	$(R)/oracles/setup.sh

findings:
	$(PY) $(R)/findings/findings.py --live

record:
	$(PY) $(R)/record.py --check tests/data/oracle-record.tsv

fresh:
	$(PY) $(R)/fresh.py --n $(FRESH_N) --seed $(FRESH_SEED)
