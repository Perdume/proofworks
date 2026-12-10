# medianet gates. Run from this directory (the root Makefile does `make -C crates/medianet`).
#
#   make verify       quick gate (<= 60 s warm on 4 vCPU): safety audit, no_std and wasm32
#                     builds, exhaustive 0-1 proof of every kernel, differential filter tests,
#                     and the Lean copy of the kernels (lean/Medianet/Kernels.lean) in sync
#                     with kernels/*.mm (the Lean proofs themselves: `make lean` at the root)
#   make verify-full  verify + throughput gate + DRAT lower-bound certificates (needs the
#                     SAT tool chain from research/medianet/tools/build_solvers.sh): MAJ3/MAJ5
#                     re-proved, every other record (THR table, MAJ_7 >= 19, cube runs) rebuilt
#                     CNF by CNF and hash-compared, short steps and sample cubes re-solved
SHELL := /bin/bash
CARGO ?= cargo
RESEARCH := ../../research/medianet
KISSAT ?= /tmp/kissat/build/kissat
DRATTRIM ?= /tmp/drat-trim/drat-trim

.PHONY: verify verify-full unsafe-audit nostd wasm kernels tests perf certs certs-maj7 lean-sync suffix-cert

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

# 5x5 u8 throughput floor from candidates/CANDIDATES.md (probe baseline on this 4 vCPU machine).
perf:
	$(CARGO) run -q --release -p medianet --bin medianet -- perf-gate 396

# Lower-bound certificates: regenerate CNFs, re-solve with DRAT output, check with drat-trim,
# and compare the CNF hashes with the committed certificate files. SEL3x3_lb12 (sel3x3 needs
# 12 ops) also re-runs the restriction-lemma check (research/medianet/exact/sel_reduction.py);
# SORT3_lb6: min, median and max of 3 values together need 6 ops. sel5x5 >= 30 and sel7x7 >= 61
# are the same lemma on MAJ5_lb10 and THR4_7 (MAJ_7 >= 19; both re-checked here).
certs:
	@test -x $(KISSAT) -a -x $(DRATTRIM) || { echo "build solvers: $(RESEARCH)/tools/build_solvers.sh"; exit 1; }
	@tmp=$$(mktemp -d); \
	  for c in MAJ3_lb4 MAJ5_lb10; do \
	    n=$${c#MAJ}; n=$${n%%_*}; g=$${c##*_lb}; \
	    KISSAT=$(KISSAT) DRATTRIM=$(DRATTRIM) $(RESEARCH)/exact/prove_lower_bound.sh $$n $$g $$tmp/$$c > /dev/null || exit 1; \
	    diff <(awk '$$2=="UNSAT"{print $$1,$$5}' $(RESEARCH)/exact/certs/$$c.cert) \
	         <(awk '$$2=="UNSAT"{print $$1,$$5}' $$tmp/$$c/$$c.cert) || { echo "$$c: CNF hash mismatch"; exit 1; }; \
	    echo "certs: $$c re-proved, DRAT checked, CNF hashes match"; \
	  done; \
	  python3 $(RESEARCH)/exact/sel_reduction.py > /dev/null || { echo "SEL3x3_lb12: restriction lemma check failed"; exit 1; }; \
	  python3 $(RESEARCH)/exact/sel_reduction.py 5 2:2,2:2,2:2,2:2,2:2 10 > /dev/null \
	    && python3 $(RESEARCH)/exact/sel_reduction.py 7 3:3,3:3,3:3,3:3,3:3,3:3,3:3 19 > /dev/null \
	    || { echo "sel5x5 >= 30 / sel7x7 >= 61: restriction lemma check failed"; exit 1; }; \
	  echo "certs: restriction lemma side conditions hold for sel5x5 >= 10 + 20 and sel7x7 >= 19 + 42"; \
	  ENC_ARGS="--heights 2,2,3" CERT=SEL3x3_lb12 TITLE="median of 7 on sorted columns 2,2,3 lower bound 10" \
	    KISSAT=$(KISSAT) DRATTRIM=$(DRATTRIM) $(RESEARCH)/exact/prove_lower_bound.sh 7 10 $$tmp/SEL3x3_lb12 > /dev/null || exit 1; \
	  diff <(awk '$$2=="UNSAT"{print $$1,$$5}' $(RESEARCH)/exact/certs/SEL3x3_lb12.cert) \
	       <(awk '$$2=="UNSAT"{print $$1,$$5}' $$tmp/SEL3x3_lb12/SEL3x3_lb12.cert) || { echo "SEL3x3_lb12: CNF hash mismatch"; exit 1; }; \
	  echo "certs: SEL3x3_lb12 lemma checked, median-of-7 (2,2,3) h < 10 re-proved, DRAT checked, CNF hashes match"; \
	  ENC_ARGS="--ranks 0,1,2" CERT=SORT3_lb6 TITLE="sort3 (min, median, max of 3) lower bound 6" \
	    KISSAT=$(KISSAT) DRATTRIM=$(DRATTRIM) $(RESEARCH)/exact/prove_lower_bound.sh 3 6 $$tmp/SORT3_lb6 > /dev/null || exit 1; \
	  diff <(awk '$$2=="UNSAT"{print $$1,$$5}' $(RESEARCH)/exact/certs/SORT3_lb6.cert) \
	       <(awk '$$2=="UNSAT"{print $$1,$$5}' $$tmp/SORT3_lb6/SORT3_lb6.cert) || { echo "SORT3_lb6: CNF hash mismatch"; exit 1; }; \
	  echo "certs: SORT3_lb6 re-proved, DRAT checked, CNF hashes match"; \
	  rm -rf $$tmp
	@set -o pipefail; python3 $(RESEARCH)/exact/check_certs.py --solve 10 --cubes 3 | sed 's/^/certs: /'
	@echo "certs: every record in exact/certs/MANIFEST.txt matches the committed encoder; steps <= 10 s re-solved"

# Full re-proof of the n = 6 and n = 7 records from scratch (about 10 h on 4 cores; verify-full
# only hash-checks them): the THR table, s(3,6) >= 15 by cube-and-conquer, then MAJ_7 >= 19
# (h <= 17 monolithic, h = 18 by cube-and-conquer with CaDiCaL LRAT proofs and lrat-check).
# Re-split decisions depend on timing, so the cube tree may differ from the committed one;
# any finished tree whose cubes and covers are all UNSAT is a refutation.
# Outputs go to $(OUT); compare them with exact/certs/ (check_certs.py hash-checks both).
OUT ?= /tmp/medianet-certs
certs-maj7:
	@test -x $(KISSAT) -a -x $(DRATTRIM) -a -x $(dir $(DRATTRIM))lrat-check -a -x /tmp/cadical/build/cadical \
	  || { echo "build solvers: $(RESEARCH)/tools/build_solvers.sh"; exit 1; }
	cd $(RESEARCH)/exact/certs && \
	  for nk in "3 2" "4 2" "4 3" "5 2" "5 3" "5 4"; do ../thr_exact.sh $$nk $(OUT)/thr || exit 1; done && \
	  RESTRICT=table6.txt RDEPTH=1 STRUCTURAL=1 HMAX=11 ../thr_exact.sh 6 2 $(OUT)/n6 && \
	  RESTRICT=table6.txt RDEPTH=1 STRUCTURAL=1 CUBES="13 14" CUBE_OPTS="--split 120" HMAX=14 \
	    ../thr_exact.sh 6 3 $(OUT)/n6 && \
	  RESTRICT=table7_s15.txt RDEPTH=2 STRUCTURAL=1 KISSAT_OPTS=--unsat CUBES=18 \
	    CUBE_OPTS="--split 120 --lrat" HMAX=18 ../thr_exact.sh 7 4 $(OUT)/n7

# OP-08: the last 10 ops of kernels/median25.mm (OpenCV's 5x5 network) are optimal for the 7
# values they read: exact synthesis with g = 1..9 gates refuted by kissat --unsat, each DRAT
# proof checked by drat-trim (~12 min on 4 vCPU, g = 9 is 5 min solve + 7 min check; research/medianet/RESULTS.md 3.2).
suffix-cert:
	@test -x $(KISSAT) -a -x $(DRATTRIM) || { echo "build solvers: $(RESEARCH)/tools/build_solvers.sh"; exit 1; }
	@tmp=$$(mktemp -d); g++ -O3 -march=native -shared -fPIC -pthread -o $$tmp/libcarebits.so $(RESEARCH)/search/carebits.cpp && \
	  CAREBITS=$$tmp/libcarebits.so KISSAT=$(KISSAT) DRATTRIM=$(DRATTRIM) $(RESEARCH)/search/suffix_cert.sh kernels/median25.mm 10 $$tmp; \
	  rc=$$?; rm -rf $$tmp; exit $$rc
