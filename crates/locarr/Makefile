# locarr gates (open-problems/OP-13). Run from crates/locarr (the root Makefile does).
#
#   make verify       quick gate (well under 60 s of checks on 4 vCPU after the build)
#   make verify-full  verify + every exact claim re-solved and its DRAT proof re-checked
CARGO ?= cargo
PY ?= python3
BIN := ../../target/release/locarr
CERTS := $(sort $(wildcard catalog/*/*.la))
TMP := $(or $(TMPDIR),/tmp)/locarr-gate
RESEARCH := ../../research/locarr

.PHONY: verify verify-full build wasm no-unsafe test catalog records bounds exact cubes cubes-test determinism cli-demo exact-full cubes-full

verify: build no-unsafe wasm test catalog records bounds exact cubes cubes-test determinism cli-demo
	@echo "locarr: all quick gates passed"

build:
	$(CARGO) build -q --release -p locarr

# Gate 1: the no_std core builds for wasm32; unsafe code is forbidden.
wasm:
	$(CARGO) build -q -p locarr --lib --no-default-features --target wasm32-unknown-unknown
no-unsafe:
	@grep -q '^#!\[forbid(unsafe_code)\]' src/lib.rs || (echo "forbid(unsafe_code) missing" && false)
	@grep -q 'no_std' src/lib.rs || (echo "no_std missing" && false)
	@echo "gate: forbid(unsafe_code) and no_std core present"

# Gate 2: unit tests, checker vs brute force, 10,000 planted faults for locate, determinism.
test:
	$(CARGO) test -q --release -p locarr

# Gate 3: every certificate passes the Rust checker and the independent Python checker.
catalog: build
	@mkdir -p $(dir $(TMP))
	@$(BIN) verify $(CERTS) > $(TMP)-rust.log || (grep FAIL $(TMP)-rust.log; false)
	@$(PY) tools/verify_la.py $(CERTS) > $(TMP)-py.log || (grep FAIL $(TMP)-py.log; false)
	@echo "gate: $(words $(CERTS)) certificates verified by the Rust and the Python checker"

# Gate 4: records.toml claims are certified and strictly below their cited sizes.
records:
	@$(PY) tools/check_records.py records.toml

# Gate 5: research/locarr/bounds.tsv: every upper bound credited to this work has a
# certificate, every counting lower bound equals `locarr bound`, lower <= upper.
bounds: build
	@$(PY) tools/check_bounds.py $(RESEARCH)/bounds.tsv $(BIN)

# Gate 6: exact claims: the CNF that the claim is about is regenerated from
# research/locarr/encode_la.py and must hash to the recorded SHA-256 (seconds).
# verify-full re-solves it and re-checks the DRAT proof with drat-trim. A cube-and-conquer
# claim (k = 13, N = 12) also runs check_cubes.py on its record and needs no open cube and
# a verified proof that the cubes cover every case.
exact:
	@$(PY) tools/check_exact.py catalog/exact/claims.tsv $(RESEARCH)/encode_la.py

# Gate 6b: the k = 13, N = 12 cube-and-conquer record behind the Gate 6 claim: both base
# formulas and both cube lists regenerate to the recorded hashes, every solved cube's
# formula rebuilds to its recorded hash, and the open cubes are counted (none).
# verify-full re-solves the cover formula and the fastest cubes and re-checks their LRAT proofs.
cubes:
	@$(PY) $(RESEARCH)/check_cubes.py $(RESEARCH)/k13n12/results.tsv

# Gate 6c: the checkers of gates 6 and 6b refuse a record without the cover proof or with an
# open cube (the k = 13 record without its cover line, and a small record of k = 7, N = 8).
cubes-test:
	@$(PY) tools/test_check_exact.py

# Gate 7: same seed and budget give a byte-identical array (1 and 3 threads).
determinism: build
	@$(BIN) gen -k 14 -v 2 --seed 9 --moves 300000 --format la --quiet -o $(TMP)-a.la
	@$(BIN) gen -k 14 -v 2 --seed 9 --moves 300000 --format la --quiet -o $(TMP)-b.la
	@cmp -s $(TMP)-a.la $(TMP)-b.la || (echo "gen is not deterministic" && false)
	@$(BIN) gen -k 14 -v 2 --seed 9 --moves 300000 --threads 3 --format la --quiet -o $(TMP)-c.la
	@$(BIN) gen -k 14 -v 2 --seed 9 --moves 300000 --threads 3 --format la --quiet -o $(TMP)-d.la
	@cmp -s $(TMP)-c.la $(TMP)-d.la || (echo "gen --threads 3 is not deterministic" && false)
	@echo "gate: deterministic output ($$(sha256sum < $(TMP)-a.la | cut -c1-16), $$(grep -c '^[01]' $(TMP)-a.la) rows for 2^14)"

# Gate 8: the whole tool chain on one example: gen a CSV suite, plant a fault, locate it.
cli-demo: build
	@$(BIN) gen --factors 'os=linux|mac|win,browser=chrome|firefox|safari,db=pg|mysql,cache=on|off,lang=ko|en' --seed 3 --quiet -o $(TMP)-demo.csv
	@$(PY) tools/plant_fault.py $(TMP)-demo.csv os=win db=mysql > $(TMP)-demo.res
	@$(BIN) locate $(TMP)-demo.csv $(TMP)-demo.res | grep -qx 'cause: os=win db=mysql' || (echo "locate did not name os=win db=mysql" && false)
	@echo "gate: gen -> planted fault -> locate names os=win db=mysql"

verify-full: verify exact-full cubes-full
exact-full:
	@$(PY) tools/check_exact.py catalog/exact/claims.tsv $(RESEARCH)/encode_la.py --solve
cubes-full:
	@$(PY) $(RESEARCH)/check_cubes.py $(RESEARCH)/k13n12/results.tsv --solve 5
