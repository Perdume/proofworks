# floatproof gates (CANDIDATES-3.md §1). Run from crates/floatproof (the root Makefile does).
#
#   make verify       quick gate, about 30 s of checks on 4 vCPU after the build
#   make verify-full  verify + the real zmij/half/std/numpy oracles, the f64 corpus
#                     rebuild and the formatter differential (needs crates.io and
#                     python3 with numpy + ml_dtypes; about 4 min on 4 vCPU)
#   make findings     re-measure the third-party defects listed in research/floatproof/REPORT.md
CARGO ?= cargo
PY ?= python3
BIN := ../../target/release/floatproof
RESEARCH := ../../research/floatproof
HARNESS := $(RESEARCH)/harness
HBIN := $(HARNESS)/target/release
TMP := $(or $(TMPDIR),/tmp)/floatproof-gate

.PHONY: verify verify-full findings build no-unsafe wasm test exhaustive certs mutate pycheck corpus32 \
	corpus64 harness-cert harness-random harness-f32 harness-half harness-diff std-f16 numpy bench \
	cert-gouscale mutate-gouscale pycheck-gouscale harness-gouscale

verify: build no-unsafe wasm test exhaustive certs mutate pycheck corpus32 cert-gouscale mutate-gouscale pycheck-gouscale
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

# Gate 6g (Go uscale, GOUSCALE.md): re-derive the four Go certificates
# (shortest output and parsing, f64 and f32) byte for byte, lemma U
# exhaustively at word sizes 2..8, Go's shortFloat on f16/bf16/e5m2 against
# the coarsest-grid rule, and parseFloat against big-integer rounding. The
# table file is pinned by hash (re-extracted from Go in harness-gouscale).
cert-gouscale: build
	@echo "461466e5d5cb58d65d0eec93834b9259003234e700a1d02106bf09c22c6b17fa  data/go_pow10tab.txt" | sha256sum -c --quiet
	@$(BIN) gouscale-cert check proofs

# Gate 6h: each of the 8 injected defects in the Go model must be rejected.
mutate-gouscale: build
	@$(BIN) gouscale-cert mutate proofs

# Gate 6i: independent Python re-derivation of the four Go certificates.
pycheck-gouscale:
	@$(PY) -I tools/check_gouscale.py proofs

# Gate 7: the f32 boundary-hard corpus is reproducible.
corpus32: build
	@mkdir -p $(TMP)/corpus
	@$(BIN) corpus $(TMP)/corpus f32 > /dev/null
	@cmp corpus/f32_hard.tsv $(TMP)/corpus/f32_hard.tsv && echo "gate: corpus/f32_hard.tsv reproduced"

verify-full: verify corpus64 harness-cert harness-random harness-f32 harness-half harness-diff std-f16 numpy bench harness-gouscale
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

# Gate 17: real Go (go1.27.5 via GOTOOLCHAIN; source files pinned by hash)
# prints and parses every certificate value, 6,000,000 random lines and all
# positive finite f32 as the model does (UNVERIFIED without go; ~5 min).
harness-gouscale: build
	@sh $(RESEARCH)/gouscale/run_go.sh $(abspath $(BIN)) $(CURDIR)/proofs full

bench: $(HBIN)/floatproof-harness
	@cd $(HARNESS) && target/release/floatproof-harness bench

findings:
	cd $(HARNESS) && $(CARGO) build -q --release --locked --bins
	gzip -dc corpus/f64_hard.tsv.gz > $(TMP)-f64.tsv && cd $(HARNESS) && target/release/lexical_corpus $(TMP)-f64.tsv
	cd $(HARNESS) && target/release/lexical_f32
	cd $(HARNESS) && target/release/teju_f32
