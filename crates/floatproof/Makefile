# floatproof gates (CANDIDATES-3.md §1). Run from crates/floatproof (the root Makefile does).
#
#   make verify       quick gate, about 35 s of checks on 4 vCPU after the build
#   make cert-yy      the yyjson / yy_double.c certificates alone (part of verify)
#   make verify-full  verify + the real zmij/half/std/numpy oracles, the f64 corpus
#                     rebuild, the formatter differential and the real yyjson / yy_double.c
#                     C code (needs crates.io, git access to github.com, a C compiler and
#                     python3 with numpy + ml_dtypes; about 4 min on 4 vCPU)
#   make harness-yy   the real yyjson / yy_double.c C code alone (part of verify-full)
#   make findings     re-measure the third-party defects listed in research/floatproof/REPORT.md
CARGO ?= cargo
PY ?= python3
CC ?= cc
BIN := ../../target/release/floatproof
RESEARCH := ../../research/floatproof
HARNESS := $(RESEARCH)/harness
HARNESS_C := $(RESEARCH)/harness-c
HBIN := $(HARNESS)/target/release
TMP := $(or $(TMPDIR),/tmp)/floatproof-gate

.PHONY: verify verify-full findings build no-unsafe wasm test exhaustive certs mutate pycheck corpus32 \
	corpus64 harness-cert harness-random harness-f32 harness-half harness-diff std-f16 numpy bench \
	cert-yy yy-certs yy-mutate yy-pycheck yy-variants harness-yy

verify: build no-unsafe wasm test exhaustive certs mutate pycheck corpus32 cert-yy
	@echo "floatproof: all quick gates passed"

build:
	$(CARGO) build -q --release -p floatproof

# Gate 1: the library is no_std, forbids unsafe code and builds for wasm32.
no-unsafe:
	@grep -q '^#!\[forbid(unsafe_code)\]' src/lib.rs || (echo "forbid(unsafe_code) missing" && false)
	@grep -q 'no_std' src/lib.rs || (echo "no_std missing" && false)
	@echo "gate: forbid(unsafe_code) and no_std core present"
wasm:
	$(CARGO) build -q -p floatproof --lib --no-default-features --target wasm32-unknown-unknown

# Gate 2: unit tests (bigint vs u128 and brute force, reference vs native f32/f64,
# model vs reference, renderers vs std, small-format examples).
test:
	$(CARGO) test -q --release -p floatproof

# Gate 3: every f16, bf16, E4M3 and E5M2 bit pattern, both tie rules, fast
# formatter == exact reference (shortest, then closest, then tie rule).
exhaustive: build
	@$(BIN) exhaustive

# Gate 4: re-derive both zmij certificates and compare them byte for byte with
# proofs/*.cert (0 failures required, the generator panics otherwise).
certs: build
	@$(BIN) zmij-cert check proofs

# Gate 5: each of the 6 injected zmij defects must make certification fail.
mutate: build
	@$(BIN) zmij-cert mutate

# Gate 6: an independent Python re-derivation (own zmij transcription, own
# reference, own floor_sum) reproduces both certificates byte for byte.
pycheck:
	@$(PY) tools/check_cert.py proofs

# Gate 7: the f32 boundary-hard corpus is reproducible.
corpus32: build
	@mkdir -p $(TMP)/corpus
	@$(BIN) corpus $(TMP)/corpus f32 > /dev/null
	@cmp corpus/f32_hard.tsv $(TMP)/corpus/f32_hard.tsv && echo "gate: corpus/f32_hard.tsv reproduced"

# Gate 7b (OP-05): the yy certificates, PROOF.md section 7. Re-derive
# proofs/yyjson_f32.cert, yyjson_f64.cert (yyjson 0.13.0) and yy_f64.cert
# (yy_double.c) byte for byte with 0 failures; each of the 8 injected yy defects
# must be rejected; tools/check_cert_yy.py re-derives all three independently.
cert-yy: yy-certs yy-mutate yy-pycheck
yy-certs: build
	@$(BIN) yy-cert check proofs
yy-mutate: build
	@$(BIN) yy-cert mutate
yy-pycheck:
	@$(PY) tools/check_cert_yy.py proofs

# Three harmless-looking changes must still certify every yy target (verify-full).
yy-variants: build
	@$(BIN) yy-cert variants

verify-full: verify corpus64 harness-cert harness-random harness-f32 harness-half harness-diff std-f16 numpy yy-variants harness-yy bench
	@echo "floatproof: all full gates passed"

# Gate 8: the f64 corpus is reproducible (compared with the committed .gz).
corpus64: build
	@mkdir -p $(TMP)/corpus
	@$(BIN) corpus $(TMP)/corpus
	@gzip -dc corpus/f64_hard.tsv.gz | cmp - $(TMP)/corpus/f64_hard.tsv && echo "gate: corpus/f64_hard.tsv.gz reproduced"
	@cmp corpus/f32_hard.tsv $(TMP)/corpus/f32_hard.tsv

$(HBIN)/floatproof-harness: $(wildcard $(HARNESS)/src/*.rs $(HARNESS)/src/bin/*.rs) $(wildcard src/*.rs)
	cd $(HARNESS) && $(CARGO) build -q --release --locked

# Gate 9: the real zmij 1.0.23 crate prints every value the certificates name
# (each S/K/I line) exactly as the certified reference renders it.
harness-cert: $(HBIN)/floatproof-harness
	@cd $(HARNESS) && target/release/floatproof-harness cert $(CURDIR)/proofs

# Gate 10: real zmij vs reference on 1,000,000 seeded random f64 bit patterns.
harness-random: $(HBIN)/floatproof-harness
	@cd $(HARNESS) && target/release/floatproof-harness random 1000000

# Gate 11: real zmij vs floatproof's zmij model on all 2^32 f32 bit patterns.
harness-f32: $(HBIN)/floatproof-harness
	@cd $(HARNESS) && target/release/floatproof-harness f32

# Gate 12: half 2.7.1 conversions agree with floatproof; census of longer output.
harness-half: $(HBIN)/floatproof-harness
	@cd $(HARNESS) && target/release/floatproof-harness half

# Gate 13: formatter differential on the corpus; the zmij rows must be perfect.
harness-diff: $(HBIN)/floatproof-harness corpus64
	@cd $(HARNESS) && target/release/floatproof-harness diff $(TMP)/corpus

# Gate 14: nightly std's own f16 formatting (RUSTC_BOOTSTRAP) agrees in 11 styles.
std-f16:
	@cd $(RESEARCH)/oracles/std_f16 && RUSTC_BOOTSTRAP=1 $(CARGO) run -q --release --locked

# Gate 15: numpy / ml_dtypes round-trips, shortness and closeness; numpy Dragon4 for f16.
numpy: build
	@$(PY) $(RESEARCH)/oracles/check_small.py $(abspath $(BIN))

# Gate 16 (OP-05): the real C code. Fetch the pinned yyjson 0.13.0 and
# yy_double.c sources (SHA-256 checked), compile them unmodified, then: both C
# pow10 tables == the model's; every value the yy certificates name (C == model,
# C == certified digits, writer text parses back); 1,000,000 seeded random f64
# through both C versions; all 2^31 positive finite f32 through yyjson's f32
# path == model. Prints UNVERIFIED without network access or a C compiler.
harness-yy: build
	@CARGO=$(CARGO) CC=$(CC) $(HARNESS_C)/run.sh $(CURDIR)/proofs

bench: $(HBIN)/floatproof-harness
	@cd $(HARNESS) && target/release/floatproof-harness bench

findings:
	cd $(HARNESS) && $(CARGO) build -q --release --locked --bins
	gzip -dc corpus/f64_hard.tsv.gz > $(TMP)-f64.tsv && cd $(HARNESS) && target/release/lexical_corpus $(TMP)-f64.tsv
	cd $(HARNESS) && target/release/lexical_f32
	cd $(HARNESS) && target/release/teju_f32
