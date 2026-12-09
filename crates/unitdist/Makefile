# unitdist gates (run from crates/unitdist; the root Makefile runs hygiene first).
#
#   make verify       quick gate (< 60 s on 4 vCPU): tests, fixtures, G449 structure and case cover
#   make verify-full  slow gate: re-solve the 53 G449 cases with CaDiCaL (pysat) and check every
#                     DRUP proof with this crate's checker (hours on 4 vCPU, ~8 GB of proofs)
CARGO ?= cargo
BIN := ../../target/release/unitdist
RES := ../../research/hadwiger-nelson
WORK ?= /tmp/unitdist-g449

.PHONY: verify verify-full build unsafe-audit wasm fixtures g449 certificates

build:
	$(CARGO) build -q --release -p unitdist

unsafe-audit:
	grep -q '^#!\[forbid(unsafe_code)\]' src/lib.rs
	grep -q '^#!\[forbid(unsafe_code)\]' src/main.rs
	@echo "unsafe-audit: forbid(unsafe_code) in lib and bin"

# 1. Moser spindle built in Q(zeta_33): exact edges, coloring, and a DRUP refutation of its
#    3-coloring formula; the same proof must not refute the 4-coloring formula.
fixtures: build
	$(BIN) graph examples/moser.k33 --exact-all-pairs
	$(BIN) cnf examples/moser.k33 --colors 3 > $(WORK)-moser3.cnf
	$(BIN) drup $(WORK)-moser3.cnf examples/moser3.drup
	$(BIN) cnf examples/moser.k33 --colors 4 > $(WORK)-moser4.cnf
	sh ../../research/hadwiger-nelson/expect_fail.sh $(BIN) drup $(WORK)-moser4.cnf examples/moser3.drup
	$(BIN) critical examples/moser.k33 --colors 3 --step 0 --certs examples/moser-critical.txt
	head -7 examples/moser-critical.txt > $(WORK)-moser-crit6.txt
	sh ../../research/hadwiger-nelson/expect_fail.sh $(BIN) critical examples/moser.k33 --colors 3 --step 0 --certs $(WORK)-moser-crit6.txt

# 2. G449 (fetched at a pinned commit, SHA-256 checked): every pair decided exactly, the 7-fold
#    rotation is an automorphism, the 53 cubes cover every 4-coloring up to symmetry, and
#    65 certificates show that G449 - v is 4-colorable for every v (vertex-critical).
g449: build
	bash $(RES)/fetch_g449.sh > /dev/null
	$(BIN) graph $(RES)/data/G449.k21 --exact-all-pairs
	$(BIN) rotation $(RES)/data/G449.k21 --step 6
	$(BIN) star $(RES)/data/G449.k21 --colors 4 --step 6 --ring-start 9 --cubes $(RES)/results/g449-cubes.txt > $(WORK)-star.txt
	grep -v '^cube ' $(WORK)-star.txt
	$(BIN) critical $(RES)/data/G449.k21 --colors 4 --step 6 --certs $(RES)/results/g449-critical.txt

# 3. Certificates written by research/hadwiger-nelson (each re-derived exactly here):
#    P27, P35, P50 and P75 (4691 vertices, every pair decided exactly) of the greedy closure are
#    5-colorable, so none of them is a 6-chromatic unit-distance graph; a 5-coloring must not
#    pass as a 4-coloring.
certificates: build
	$(BIN) graph $(RES)/results/P27-5col.k21 --colors 5
	$(BIN) graph $(RES)/results/P35-5col.k21 --colors 5
	$(BIN) graph $(RES)/results/P50-5col.k21 --colors 5
	$(BIN) graph $(RES)/results/P75-5col.k21 --colors 5 --exact-all-pairs
	sh $(RES)/expect_fail.sh $(BIN) graph $(RES)/results/P35-5col.k21 --colors 4

wasm:
	$(CARGO) build -q --release -p unitdist --lib --target wasm32-unknown-unknown

verify: unsafe-audit wasm
	$(CARGO) test -q --release -p unitdist
	$(MAKE) --no-print-directory fixtures g449 certificates

verify-full: verify
	python3 $(RES)/g449_solve.py $(RES)/data/G449.k21 $(WORK)
	python3 $(RES)/g449_check.py $(RES)/data/G449.k21 $(WORK)
