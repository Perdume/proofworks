# choicealloc gates. Run from the repository root as `make verify.choicealloc`, or here as `make verify`.
#
#   make verify       quick gate (no network; about 2 s of tests on 4 vCPU after the build):
#     hygiene         no_std, forbid(unsafe_code), no `unsafe` in src/ (zero external
#                     dependencies is checked by the root Makefile; satkit is a dev-dependency
#                     used only by the tests as an independent MaxSAT oracle)
#     nostd, wasm     the library builds without std, and for wasm32-unknown-unknown
#     test            cargo test --release:
#                     - flow: 3,000 random small networks (demand 0-2, closed places, load
#                       steps) = enumeration of every answer; the checker accepts the optimum,
#                       accepts no worse answer, refuses over-capacity and potentials moved by
#                       one across a tight arc
#                     - choices: 4,000 small problems (groups, draws, fixed, forbidden, demand
#                       2, strict draws) = enumeration of the objective written from its
#                       definition; 1,500 tied problems for the strict draw order
#                     - oracles: 200 cases = Kuhn-Munkres (p31_alloc.hungarian), 40 = MaxSAT
#                       (p31_alloc.wcnf + satkit CLI), 300 = satkit MaxSAT in process with
#                       groups and draws, P35 8/8 small = MaxSAT and 3 large = the probe's flow
#                     - certificates: swaps of two people, a person in a full place, moved
#                       potentials, wrong cost all refused; 20,000 mutated certificates
#                     - same input same bytes (pinned digest), 1,200 x 40 under 50 ms and
#                       5,000 x 100 under 1 s, i128 headroom, Boston's 1st-choice bound
#                     - command line: solve -> verify, edited results refused, names checked
#                       with line numbers, compare, score tables
#   make verify-full  verify + 100,000 small cases of each kind, the committed oracle corpora
#                     re-derived from the probes byte for byte (drift), and a fresh 2,000-case
#                     Kuhn-Munkres corpus (about 2 minutes, most of it the P35 probe's flow)
SHELL := /bin/bash
CARGO ?= cargo
PY ?= python3
ROOT := ../..
R := $(ROOT)/research/choicealloc
D := tests/data
LOG := $(ROOT)/target/choicealloc-test.log
OTMP ?= /tmp/choicealloc-oracle

.PHONY: verify verify-full hygiene nostd wasm test long oracle-drift oracle-fresh

verify: hygiene nostd wasm test

hygiene:
	@grep -qx '#!\[no_std\]' src/lib.rs || { echo 'choicealloc: src/lib.rs is not #![no_std]'; exit 1; }
	@grep -qx '#!\[forbid(unsafe_code)\]' src/lib.rs || { echo 'choicealloc: missing #![forbid(unsafe_code)]'; exit 1; }
	@if grep -rnwE 'unsafe' src --include=*.rs | grep -v 'forbid(unsafe_code)'; then echo 'choicealloc: unsafe in src/'; exit 1; fi
	@echo 'choicealloc: no_std, forbid(unsafe_code), no unsafe blocks'

nostd:
	$(CARGO) build -q -p choicealloc --lib --no-default-features

wasm:
	$(CARGO) build -q -p choicealloc --lib --no-default-features --target wasm32-unknown-unknown
	@echo 'choicealloc: wasm32-unknown-unknown no_std build ok'

test:
	@mkdir -p $(ROOT)/target
	@$(CARGO) test -q --release -p choicealloc -- --nocapture > $(LOG) 2>&1 || { tail -60 $(LOG); exit 1; }
	@grep -oE '^\.*(flow tiny|choices tiny|strict draw|oracle|p35|certificates|determinism|speed|weights|compare) ?.*' $(LOG) | sed 's/^\.*/choicealloc: /'
	@grep -E '^test result' $(LOG) | awk '{p+=$$4; f+=$$6} END {print "choicealloc: " p " tests passed, " f " failed"}'

verify-full: verify long oracle-drift oracle-fresh

long:
	@set -o pipefail; CHOICEALLOC_TINY=100000 $(CARGO) test -q --release -p choicealloc --test gate tiny -- --nocapture 2>&1 | grep -E '^\.*(flow tiny|choices tiny)|panicked|test result' | sed 's/^\.*/choicealloc: /'

oracle-drift:
	@mkdir -p $(OTMP)
	$(CARGO) build -q --release -p satkit
	$(PY) -I $(R)/oracle.py hungarian --cases 200 --seed 1 --out $(OTMP)/hungarian-200.jsonl
	cmp $(OTMP)/hungarian-200.jsonl $(D)/hungarian-200.jsonl
	$(PY) -I $(R)/oracle.py maxsat $(ROOT)/target/release/satkit --cases 40 --seed 2 --out $(OTMP)/maxsat-40.jsonl
	cmp $(OTMP)/maxsat-40.jsonl $(D)/maxsat-40.jsonl
	$(PY) -I $(R)/oracle.py p35 $(ROOT)/target/release/satkit --out $(OTMP)/p35.jsonl
	cmp $(OTMP)/p35.jsonl $(D)/p35.jsonl
	@echo 'choicealloc: oracle corpora re-derived byte for byte'

oracle-fresh:
	@mkdir -p $(OTMP)
	$(PY) -I $(R)/oracle.py hungarian --cases 2000 --seed 3 --out $(OTMP)/hungarian-2000.jsonl
	@set -o pipefail; CHOICEALLOC_CORPUS=$(OTMP)/hungarian-2000.jsonl $(CARGO) test -q --release -p choicealloc --test gate hungarian -- --nocapture 2>&1 | grep -E 'oracle|panicked|test result' | sed 's/^/choicealloc: fresh /'
