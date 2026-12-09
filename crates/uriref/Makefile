# uriref gate. Run from the repository root as `make verify.uriref`, or here as
# `make verify`.
#
# verify (quick, no network; a few seconds):
#   hygiene   no_std + alloc, forbid(unsafe_code), no `unsafe` in src/
#   wasm      the library builds for wasm32-unknown-unknown without std
#   test      cargo test --release:
#             - oracle: the RFC 3986 section 5.4 examples (normal + abnormal),
#               and a differential against Go net/url ResolveReference over
#               authority-ful bases (research/round41).
#             - oracle (join models): uriref::python::urljoin and
#               uriref::go::resolve_reference against 10,421 pairs resolved by
#               CPython 3.13 urljoin and Go 1.24 Parse + ResolveReference +
#               String, errors included (research/uriref/join).
#             - robustness: 2M random texts never panic, parse/recompose is the
#               identity, and remove_dot_segments is an idempotent, dot-segment-
#               free projection; absolute references resolve to themselves.
#             - documented: remove_dot_segments worked examples.
#
# verify-full also runs live: fresh random pairs (seed: the current hour unless
# ORACLE_SEED is given) resolved by the python3 and go on PATH, through both
# join models; then oracle-drift (scripts/oracle-drift.sh uriref): the pinned
# oracle re-derives the committed corpus in a scratch directory and any byte
# difference fails (exit 1); an oracle that cannot run here fails as
# UNVERIFIED (exit 2). Pins: scripts/oracle-pins.env and the lockfiles under
# research/; table in research/ORACLES.md.

SHELL := /bin/bash
CARGO ?= cargo
ROOT := ../..
RES := $(ROOT)/research/round41/uriref

.PHONY: verify verify-full hygiene wasm test live oracle-drift

verify: hygiene wasm test

hygiene:
	@grep -qx '#!\[no_std\]' src/lib.rs || { echo 'uriref: src/lib.rs is not #![no_std]'; exit 1; }
	@grep -qx '#!\[forbid(unsafe_code)\]' src/lib.rs || { echo 'uriref: missing #![forbid(unsafe_code)]'; exit 1; }
	@! grep -rnw unsafe src --include=*.rs || { echo 'uriref: unsafe in src/'; exit 1; }
	@echo 'uriref: no_std, forbid(unsafe_code), no unsafe blocks'

wasm:
	$(CARGO) build -q -p uriref --lib --no-default-features --target wasm32-unknown-unknown
	@echo 'uriref: wasm32-unknown-unknown no_std build ok'

LOG := $(ROOT)/target/uriref-test.log
test:
	@mkdir -p $(ROOT)/target
	$(CARGO) test -q --release -p uriref -- --nocapture > $(LOG) 2>&1 || { tail -60 $(LOG); exit 1; }
	@grep -oE '(oracle|robustness|documented):.*' $(LOG)

verify-full: verify live oracle-drift

ORACLE_SEED ?= $(shell date +%Y%m%d%H)
LIVE_N ?= 100000
JOIN := $(abspath $(ROOT)/research/uriref/join)
live:
	cd $(JOIN) && python3 -I gen_cases.py --random $(ORACLE_SEED) $(LIVE_N) live && python3 -I oracle_py.py live && go run oracle.go live
	URIREF_JOIN_LIVE=$(JOIN)/live $(CARGO) test -q --release -p uriref --test join live -- --ignored --nocapture > $(LOG) 2>&1 || { tail -60 $(LOG); exit 1; }
	@grep -oE 'oracle:.*' $(LOG)

oracle-drift:
	@$(ROOT)/scripts/oracle-drift.sh uriref
