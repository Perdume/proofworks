# sortnet gates (run from crates/sortnet; the root Makefile runs hygiene first).
#
#   make verify       quick gate (< 60 s on 4 vCPU)
#   make verify-full  slow gate: full benchmark, search pipeline re-derivation, 1-thread re-checks
CARGO ?= cargo
BIN := ../../target/release/sortnet
NETS := $(wildcard networks/*.txt)

.PHONY: verify verify-full build unsafe-audit networks kernels perf

build:
	$(CARGO) build -q --release -p sortnet

# `unsafe` may only appear in src/arch.rs (runtime AVX2 dispatch of safe code).
unsafe-audit:
	@if grep -n "unsafe" src/*.rs src/search/*.rs | grep -v "^src/arch.rs:" | grep -v "deny(unsafe_code)" | grep -v "^src/lib.rs:.*//" ; then \
		echo "unsafe outside src/arch.rs" >&2; exit 1; else echo "unsafe-audit: only src/arch.rs"; fi

# 1. every stored network sorts all 2^n inputs (each well under 1 s for n <= 32);
#    the record tag is printed against the 2026-11-20 bound snapshot (src/records.rs)
networks: build
	$(BIN) records $(NETS)

# 2. kernels agree with sort_unstable on all 0-1 inputs (n <= 16) and 10^7 random arrays
kernels: build
	$(BIN) selftest --n 10000000

# 3. 32-key u32 batch sort is >= 5x sort_unstable on this machine
perf: build
	$(BIN) bench --quick

verify: unsafe-audit
	$(CARGO) test -q --release -p sortnet
	$(MAKE) --no-print-directory networks kernels perf

verify-full: verify
	$(BIN) bench
	SORTNET_THREADS=1 $(BIN) verify --threads 1 $(NETS)
	python3 ../../research/sortnet/reproduce.py --quick
