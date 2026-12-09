# cronspec gate. Run from the repository root as `make verify.cronspec`, or
# here as `make verify`.
#
# verify (quick, no network, no oracles; about 40 s on 4 vCPU from a cold
# build, about 5 s warm):
#   hygiene   no_std + alloc, forbid(unsafe_code), no `unsafe` anywhere in src/
#             (zero external dependencies is checked by the root Makefile)
#   wasm      the library builds for wasm32-unknown-unknown without std
#   test      cargo test --release: unit tests (incl. robfig fast path == port),
#             the conformance suites (11,052 cases recorded from cronie,
#             robfig/cron and Quartz: 0 mismatches required), next/prev against
#             brute-force enumeration (10,000 expressions), lint claims against
#             the recorded oracle runs, doc tests
#
# verify-full (needs cc, git, go, java + curl, node + npm, pip; network on the
# first oracle and library build):
#   oracles   build cronie (its own entry.c + crond loop replay), robfig/cron
#             v3.0.1 and Quartz 2.5.2 oracles (research/cronspec/oracles)
#   record    re-run the oracles over every suite case: byte-identical suites
#   lintrec   re-run both oracles over the lint corpus and every witness start:
#             byte-identical tests/data/lint_record.tsv
#   brute     next/prev against brute force for BRUTE_N expressions per dialect
#   libs      install croniter, cron-parser, croner, gronx at pinned versions
#   findings  every FINDINGS.md case reproduces in its library, and cronspec
#             gives the recorded reference answer
#   survey    the five-library survey table is unchanged (survey/results/summary.txt)

SHELL := /bin/bash
.SHELLFLAGS := -o pipefail -c
CARGO ?= cargo
PY ?= python3
ROOT := ../..
R := $(ROOT)/research/cronspec
BRUTE_N ?= 20000

.PHONY: verify verify-full hygiene wasm test oracles record lintrec brute libs findings survey

verify: hygiene wasm test

hygiene:
	@grep -qx '#!\[no_std\]' src/lib.rs || { echo 'cronspec: src/lib.rs is not #![no_std]'; exit 1; }
	@grep -qx '#!\[forbid(unsafe_code)\]' src/lib.rs || { echo 'cronspec: missing #![forbid(unsafe_code)]'; exit 1; }
	@! grep -rnw unsafe src --include=*.rs | grep -v 'forbid(unsafe_code)' || { echo 'cronspec: unsafe in src/'; exit 1; }
	@echo 'cronspec: no_std, forbid(unsafe_code), no unsafe blocks'

wasm:
	$(CARGO) build -q -p cronspec --lib --no-default-features --target wasm32-unknown-unknown
	@echo 'cronspec: wasm32-unknown-unknown no_std build ok'

LOG := $(ROOT)/target/cronspec-test.log
test:
	@mkdir -p $(ROOT)/target
	$(CARGO) test -q --release -p cronspec -- --nocapture > $(LOG) 2>&1 || { tail -60 $(LOG); exit 1; }
	@grep -oE '(suite total|bruteforce|lint):.*' $(LOG)
	@grep -qE '^suite total: [0-9]+ cases, 0 mismatches$$' $(LOG) || { echo 'cronspec: suite summary missing'; exit 1; }

verify-full: verify oracles record lintrec brute libs findings survey

oracles:
	$(R)/oracles/cronie/build.sh
	$(R)/oracles/robfig/build.sh
	$(R)/oracles/quartz/build.sh

record:
	$(PY) $(R)/record.py --check 2> >(grep -v '^Picked up' >&2)

lintrec:
	$(CARGO) build -q --release -p cronspec
	$(PY) $(R)/lint_record.py --check

brute:
	CRONSPEC_BRUTE_N=$(BRUTE_N) $(CARGO) test -q --release -p cronspec --test bruteforce -- --nocapture 2>&1 | grep -E '^bruteforce:'

libs:
	$(R)/survey/install.sh

findings:
	$(CARGO) build -q --release -p cronspec
	$(PY) $(R)/findings/findings.py 2> >(grep -v '^Picked up' >&2)

survey:
	$(PY) $(R)/survey/survey.py --check | tail -1
