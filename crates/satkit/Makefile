# satkit gates. Run from the repository root as `make verify.satkit`, or here as `make verify`.
#
#   make verify       quick gate (no network; about 30 s on 4 vCPU from a warm build):
#     hygiene         no_std, forbid(unsafe_code), no `unsafe` in src/
#                     (zero external dependencies is checked by the root Makefile)
#     nostd, wasm     the library builds without std, and for wasm32-unknown-unknown
#     test            cargo test --release:
#                     - random: 100,000 formulas of 1-16 variables against exhaustive
#                       enumeration (every SAT model checked, every UNSAT DRAT proof replayed);
#                       60,000 assumption calls (failed assumptions confirmed unsatisfiable by
#                       enumeration); 5,000 incremental clause sequences; 300 threshold 3-SAT
#                       formulas of 20-60 variables under two configurations
#                     - satlib: 28 committed SATLIB uf/uuf 50, 100, 250 instances, models and
#                       DRAT proofs checked
#                     - encode: sequential counter, totalizer (both ways, extended on demand),
#                       at-most-one and pseudo-Boolean BDDs against every assignment of up to
#                       9 inputs and every bound
#                     - maxsat: 5,000 random weighted instances x 4 algorithm settings against
#                       enumeration; anytime stop returns the best solution and a valid bound;
#                       a hint (a solution to start from) is the first solution and changes
#                       no optimum (3,000 instances x 4 settings)
#                     - formats: DIMACS CNF/WCNF/DRAT shapes and round trips; 100,000 mutated
#                       inputs without a panic; 30,000 random proofs, the checker accepts none
#                       for a satisfiable formula; tampered solver proofs rejected
#                     - roster: the round-4 probe CNF (79,050 variables, 159,641 clauses) solved,
#                       schedule checked by a rule checker; an understaffed month (MaxSAT, 4 s)
#                       returns a roster whose reported empty slots equal the real shortfall
#                     - cli
#     memory          peak RSS of `satkit solve` on the roster CNF under 100 MB
#   make verify-full  verify + oracles (network once into /tmp/satkit-data, pinned by SHA-256):
#                     SATLIB uf50/uuf50/uf100/uuf100 (4,000) and 20 of uf/uuf250 solved, every
#                     model checked by Python, every UNSAT proof checked by drat-trim built from
#                     source; roster CNF and understaffed MaxSAT timed in node through wasm32
SHELL := /bin/bash
CARGO ?= cargo
PY ?= python3
ROOT := ../..
R := $(ROOT)/research/satkit
LOG := $(ROOT)/target/satkit-test.log
BIN := $(ROOT)/target/release/satkit

.PHONY: verify verify-full hygiene nostd wasm test memory satlib wasm-bench

verify: hygiene nostd wasm test memory

hygiene:
	@grep -qx '#!\[no_std\]' src/lib.rs || { echo 'satkit: src/lib.rs is not #![no_std]'; exit 1; }
	@grep -qx '#!\[forbid(unsafe_code)\]' src/lib.rs || { echo 'satkit: missing #![forbid(unsafe_code)]'; exit 1; }
	@if grep -rnwE 'unsafe' src --include=*.rs | grep -v 'forbid(unsafe_code)'; then echo 'satkit: unsafe in src/'; exit 1; fi
	@echo 'satkit: no_std, forbid(unsafe_code), no unsafe blocks'

nostd:
	$(CARGO) build -q -p satkit --lib --no-default-features

wasm:
	$(CARGO) build -q -p satkit --lib --no-default-features --target wasm32-unknown-unknown
	@echo 'satkit: wasm32-unknown-unknown no_std build ok'

test:
	@mkdir -p $(dir $(LOG))
	$(CARGO) test -q --release -p satkit -- --nocapture > $(LOG) 2>&1 || { tail -60 $(LOG); exit 1; }
	@grep -oE '(random vs enumeration|random 3-SAT at the threshold|assumptions|incremental|satlib sample|cardinality|pseudo-Boolean|maxsat vs enumeration|maxsat hint|fuzz|checker soundness|tampered proofs|roster|cli): .*' $(LOG) | sed 's/^/satkit: /'

memory:
	$(CARGO) build -q --release -p satkit
	@$(PY) $(R)/roster_cnf.py cnf $(ROOT)/target/satkit-roster.cnf 2>/dev/null
	@$(PY) -c "import resource,subprocess,sys,time; t=time.time(); r=subprocess.run(['$(BIN)','solve','$(ROOT)/target/satkit-roster.cnf'],stdout=subprocess.DEVNULL); ms=(time.time()-t)*1e3; kb=resource.getrusage(resource.RUSAGE_CHILDREN).ru_maxrss; print(f'satkit: roster CNF via CLI {ms:.0f} ms (parse included), peak RSS {kb/1024:.1f} MB'); sys.exit(0 if r.returncode==10 and kb < 100*1024 else 1)"

verify-full: verify satlib wasm-bench

satlib:
	bash $(R)/satlib_full.sh

wasm-bench:
	cd $(R)/wasmbench && CARGO_TARGET_DIR=$(abspath $(ROOT))/target/wasmbench $(CARGO) build -q --release --target wasm32-unknown-unknown
	@$(PY) $(R)/roster_cnf.py wcnf $(ROOT)/target/satkit-roster.wcnf 2>/dev/null
	@$(PY) $(R)/roster_cnf.py cnf $(ROOT)/target/satkit-roster.cnf 2>/dev/null
	node $(R)/wasmbench/bench.mjs $(ROOT)/target/wasmbench/wasm32-unknown-unknown/release/satkit_wasmbench.wasm $(ROOT)/target/satkit-roster.cnf $(ROOT)/target/satkit-roster.wcnf 4000
