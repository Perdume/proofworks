# seqcov gates. Run from crates/seqcov (the root Makefile does).
#
#   make verify       quick gate (about 30 s of checks on 4 vCPU after the build)
#   make verify-full  verify + SAT certificates: SeqCAN(3,9) >= 9 and the finished
#                     case-B pieces of the SeqCAN(3,11) search, each a kissat DRAT
#                     proof re-checked by drat-trim (needs the solvers from
#                     research/medianet/tools/build_solvers.sh; ~20 min)
CARGO ?= cargo
PY ?= python3
BIN := ../../target/release/seqcov
ARRAYS := $(sort $(wildcard catalog/*/*.sca))
TMP := $(or $(TMPDIR),/tmp)/seqcov-gate
RESEARCH := ../../research/seqcov

.PHONY: verify verify-full build wasm no-unsafe test catalog bounds records determinism constraints certs

verify: build no-unsafe wasm test catalog bounds records determinism constraints
	@echo "seqcov: all quick gates passed"

build:
	$(CARGO) build -q --release -p seqcov

# no_std core builds for wasm32, unsafe code is forbidden.
wasm:
	$(CARGO) build -q -p seqcov --lib --no-default-features --target wasm32-unknown-unknown
no-unsafe:
	@grep -q '^#!\[forbid(unsafe_code)\]' src/lib.rs || (echo "forbid(unsafe_code) missing" && false)
	@grep -q '^#!\[no_std\]' src/lib.rs || (echo "no_std missing" && false)
	@echo "gate: forbid(unsafe_code) and no_std core present"

# Unit tests, 10,000 random problems (generated suites always verify and keep
# every constraint), feasibility vs brute force over linear extensions,
# determinism, catalog arrays.
test:
	$(CARGO) test -q --release -p seqcov

# Every stored array passes the Rust verifier and the independent Python one,
# and src/catalog_list.rs lists exactly the files in catalog/.
catalog: build
	@$(PY) tools/gen_catalog.py --check
	@$(BIN) verify $(ARRAYS) > $(TMP)-rust.log || (grep FAIL $(TMP)-rust.log; false)
	@$(PY) tools/verify_sca.py $(ARRAYS) > $(TMP)-py.log || (grep FAIL $(TMP)-py.log; false)
	@echo "gate: $(words $(ARRAYS)) stored arrays verified by the Rust and the Python checker"

# Stored sizes against the published bounds (research/seqcov/bounds.tsv):
# never below a lower bound, exact sizes equal the proved value, and anything
# below the best published upper bound must be a records.toml entry.
bounds:
	@$(PY) tools/check_catalog.py $(RESEARCH)/bounds.tsv records.toml $(ARRAYS)

records:
	@$(PY) tools/check_records.py records.toml $(RESEARCH)/bounds.tsv

# Same seed and budget give byte-identical suites.
determinism: build
	@$(BIN) gen --count 14 --seed 7 --moves 300000 --no-catalog -o $(TMP)-a.txt 2>/dev/null
	@$(BIN) gen --count 14 --seed 7 --moves 300000 --no-catalog -o $(TMP)-b.txt 2>/dev/null
	@cmp -s $(TMP)-a.txt $(TMP)-b.txt && echo "gate: deterministic output ($$(sha256sum < $(TMP)-a.txt | cut -c1-16))"

# Constraints and kept tests through the CLI, checked by both verifiers.
constraints: build
	@printf 'login browse cart pay logout search help\n' > $(TMP)-kept.txt
	@$(BIN) gen --events login,browse,cart,pay,logout,search,help --before login:logout --before login:pay \
	  --before cart:pay --tests $(TMP)-kept.txt --format csv -o $(TMP)-c.csv 2>/dev/null
	@head -1 $(TMP)-c.csv | grep -qx 'login,browse,cart,pay,logout,search,help' || (echo "kept test not first" && false)
	@$(BIN) verify --before login:logout --before login:pay --before cart:pay $(TMP)-c.csv > /dev/null
	@$(PY) tools/verify_sca.py --before login:logout --before login:pay --before cart:pay $(TMP)-c.csv > /dev/null
	@echo "gate: constrained suite with a kept test passes both verifiers ($$(wc -l < $(TMP)-c.csv) tests)"

verify-full: verify certs
certs:
	bash $(RESEARCH)/certify.sh
