# blockmodel gates. Run from the repository root as `make verify.blockmodel`, or here as `make verify`.
#
#   make verify       quick gate (no network; about 25 s on 4 vCPU from a warm build):
#     hygiene         no_std, forbid(unsafe_code), no `unsafe` in src/
#                     (zero external dependencies is checked by the root Makefile; satkit is a
#                     dev-dependency used only by the tests to solve encodings)
#     nostd, wasm     the library builds without std, and for wasm32-unknown-unknown
#     test            cargo test --release:
#                     - random: 2,000 random small models, MaxSAT optimum of the encoding =
#                       brute-force fewest choices left out over every plan, no plan <=> hard
#                       UNSAT, solver plan checked, bound <= optimum; 3,000 random plans
#                       (valid or not) pinned into the encoding: satisfiable exactly when the
#                       checker finds no hard violation, at the checker's cost; 60 medium
#                       models whose solver plans pass the checker at the solver's cost
#                     - fixtures: every rule positive and negative, exact Korean messages,
#                       pinned encoding agrees; the bound's three reasons word for word
#                     - school: 240 students x 5 choices in 6 blocks and x 6 in 7 blocks keep
#                       every choice (proven optimal); 5 choices in 5 blocks: a checked plan
#                       within 5 s
#                     - fuzz: 100,000 byte- and tree-mutated model JSON documents, mutated
#                       plans, garbage solver bits, plans out of range, 24 invalid models
#                       built in code
#                     - cli, doc and unit tests
#   make verify-full  verify with 10 times the random cases and a 60 s run of the tight school
SHELL := /bin/bash
CARGO ?= cargo
ROOT := ../..
LOG := $(ROOT)/target/blockmodel-test.log

.PHONY: verify verify-full hygiene nostd wasm test test-full

verify: hygiene nostd wasm test

hygiene:
	@grep -qx '#!\[no_std\]' src/lib.rs || { echo 'blockmodel: src/lib.rs is not #![no_std]'; exit 1; }
	@grep -qx '#!\[forbid(unsafe_code)\]' src/lib.rs || { echo 'blockmodel: missing #![forbid(unsafe_code)]'; exit 1; }
	@if grep -rnwE 'unsafe' src --include=*.rs | grep -v 'forbid(unsafe_code)'; then echo 'blockmodel: unsafe in src/'; exit 1; fi
	@echo 'blockmodel: no_std, forbid(unsafe_code), no unsafe blocks'

nostd:
	$(CARGO) build -q -p blockmodel --lib --no-default-features

wasm:
	$(CARGO) build -q -p blockmodel --lib --no-default-features --target wasm32-unknown-unknown
	@echo 'blockmodel: wasm32-unknown-unknown no_std build ok'

test:
	@mkdir -p $(ROOT)/target
	$(CARGO) test -q --release -p blockmodel -- --nocapture > $(LOG) 2>&1 || { tail -60 $(LOG); exit 1; }
	@grep -oE '(random vs brute force|pinned plans|random medium|school|fuzz|cli): .*' $(LOG) | sed 's/^/blockmodel: /'
	@grep -E '^test result' $(LOG) | awk '{p+=$$4; f+=$$6} END {print "blockmodel: " p " tests passed, " f " failed"}'

verify-full: hygiene nostd wasm test-full

test-full:
	@mkdir -p $(ROOT)/target
	BLOCKMODEL_FULL=1 $(CARGO) test -q --release -p blockmodel -- --nocapture > $(LOG) 2>&1 || { tail -60 $(LOG); exit 1; }
	@grep -oE '(random vs brute force|pinned plans|random medium|school|fuzz|cli): .*' $(LOG) | sed 's/^/blockmodel: /'
	@grep -E '^test result' $(LOG) | awk '{p+=$$4; f+=$$6} END {print "blockmodel: " p " tests passed, " f " failed"}'
