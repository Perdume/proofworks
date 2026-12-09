# medianet gates. Run from this directory (the root Makefile does `make -C crates/medianet`).
#
#   make verify       quick gate (<= 60 s warm on 4 vCPU): safety audit, no_std and wasm32
#                     builds, exhaustive 0-1 proof of every kernel, differential filter tests,
#                     and the Lean copy of the kernels (lean/Medianet/Kernels.lean) in sync
#                     with kernels/*.mm (the Lean proofs themselves: `make lean` at the root)
#   make verify-full  verify + throughput gate + DRAT lower-bound certificates (needs the
#                     SAT tool chain from research/medianet/tools/build_solvers.sh)
SHELL := /bin/bash
CARGO ?= cargo
RESEARCH := ../../research/medianet
KISSAT ?= /tmp/kissat/build/kissat
DRATTRIM ?= /tmp/drat-trim/drat-trim

.PHONY: verify verify-full unsafe-audit nostd wasm kernels tests perf certs lean-sync

verify: unsafe-audit nostd wasm kernels tests lean-sync

# `unsafe` is denied crate-wide; only the CPU-dispatch module may opt out.
unsafe-audit:
	@grep -q '^#!\[deny(unsafe_code)\]' src/lib.rs || { echo "lib.rs must deny(unsafe_code)"; exit 1; }
	@bad=$$(grep -rlE '\bunsafe\b|allow\(unsafe_code\)' src | grep -v '^src/dispatch.rs$$' || true); \
	  if [ -n "$$bad" ]; then echo "unsafe outside src/dispatch.rs: $$bad"; exit 1; fi
	@echo "unsafe-audit: only src/dispatch.rs uses unsafe (target-feature calls, bounds-checked vector loads/stores)"

nostd:
	$(CARGO) build -q -p medianet --no-default-features --lib

wasm:
	$(CARGO) build -q -p medianet --no-default-features --lib --target wasm32-unknown-unknown

# Exhaustive 0-1 verification of every kernels/*.mm, live-count headers rechecked.
kernels:
	$(CARGO) run -q --release -p medianet --bin medianet -- verify

tests:
	$(CARGO) test -q --release -p medianet

# The Lean proofs (lean/Medianet) are about a generated copy of kernels/*.mm; editing a
# kernel without regenerating it must fail here, not only in the Lean job.
lean-sync:
	@python3 ../../lean/Medianet/gen_kernels.py --check

verify-full: verify perf certs

# 5x5 u8 throughput floor from CANDIDATES.md (probe baseline on this 4 vCPU machine).
perf:
	$(CARGO) run -q --release -p medianet --bin medianet -- perf-gate 396

# Lower-bound certificates: regenerate CNFs, re-solve with DRAT output, check with drat-trim,
# and compare the CNF hashes with the committed certificate files.
certs:
	@test -x $(KISSAT) -a -x $(DRATTRIM) || { echo "build solvers: $(RESEARCH)/tools/build_solvers.sh"; exit 1; }
	@tmp=$$(mktemp -d); \
	  for c in MAJ3_lb4 MAJ5_lb10; do \
	    n=$${c#MAJ}; n=$${n%%_*}; g=$${c##*_lb}; \
	    KISSAT=$(KISSAT) DRATTRIM=$(DRATTRIM) $(RESEARCH)/exact/prove_lower_bound.sh $$n $$g $$tmp/$$c > /dev/null || exit 1; \
	    diff <(awk '$$2=="UNSAT"{print $$1,$$5}' $(RESEARCH)/exact/certs/$$c.cert) \
	         <(awk '$$2=="UNSAT"{print $$1,$$5}' $$tmp/$$c/$$c.cert) || { echo "$$c: CNF hash mismatch"; exit 1; }; \
	    echo "certs: $$c re-proved, DRAT checked, CNF hashes match"; \
	  done; rm -rf $$tmp
