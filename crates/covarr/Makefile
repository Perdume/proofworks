# covarr gates (CANDIDATES.md §2.2). Run from crates/covarr (the root Makefile does).
#
#   make verify       quick gate (<= 60 s of checks on 4 vCPU after the build)
#   make verify-full  verify + full benchmark re-run (60 s per instance, ~12 min on 4 vCPU)
CARGO ?= cargo
PY ?= python3
BIN := ../../target/release/covarr
CERTS := $(sort $(wildcard catalog/*/*.ca))
DET := $(or $(TMPDIR),/tmp)/covarr-det

.PHONY: verify verify-full build wasm no-unsafe test catalog bench-gate records determinism bench lean-sync

verify: build no-unsafe wasm test catalog bench-gate records determinism lean-sync
	@echo "covarr: all quick gates passed"

build:
	$(CARGO) build -q --release -p covarr

# Gate 1 (crate part): no_std core builds for wasm32, unsafe code is forbidden.
wasm:
	$(CARGO) build -q -p covarr --lib --no-default-features --target wasm32-unknown-unknown
no-unsafe:
	@grep -q '^#!\[forbid(unsafe_code)\]' src/lib.rs || (echo "forbid(unsafe_code) missing" && false)
	@grep -q 'no_std' src/lib.rs || (echo "no_std missing" && false)
	@echo "gate: forbid(unsafe_code) and no_std core present"

# Gates 4 (anchors), 5 (determinism, library level) and 6 (constraints vs brute force) + unit tests.
test:
	$(CARGO) test -q --release -p covarr

# Gate 2: every certificate passes the Rust verifier and the independent Python verifier.
catalog: build
	@$(BIN) verify $(CERTS) > $(DET)-rust.log || (grep FAIL $(DET)-rust.log; false)
	@$(PY) tools/verify_ca.py $(CERTS) > $(DET)-py.log || (grep FAIL $(DET)-py.log; false)
	@echo "gate: $(words $(CERTS)) certificates verified by the Rust and the Python checker"

# Gate 2b: every certificate has a byte-identical Lean copy in lean/Covarr/Catalog, where
# `make lean` proves it is the covering array its header names (lean/Covarr/README.md).
# Python only; regenerate with lean/scripts/gen_covarr_catalog.py.
lean-sync:
	@$(PY) ../../lean/scripts/gen_covarr_catalog.py --check

# Gate 3: benchmark table (bench/results.tsv) vs greedy baselines; every covarr
# entry must be backed by a verified certificate in catalog/bench.
bench-gate:
	@$(PY) tools/bench_gate.py bench/results.tsv catalog/bench

# Gate 7: records.toml claims are smaller than their cited bounds and certified.
records:
	@$(PY) tools/check_records.py records.toml

# Gate 5 (CLI level): same seed and budget give a byte-identical certificate.
determinism: build
	@$(BIN) ca 3 12 3 --seed 5 --moves 1500000 --group-moves 300000 --threads 2 --quiet -o $(DET)-a.ca
	@$(BIN) ca 3 12 3 --seed 5 --moves 1500000 --group-moves 300000 --threads 2 --quiet -o $(DET)-b.ca
	@cmp -s $(DET)-a.ca $(DET)-b.ca && echo "gate: deterministic output ($$(sha256sum < $(DET)-a.ca | cut -c1-16))"

verify-full: verify bench
bench: build
	bash ../../research/covarr/bench/run_bench.sh
