# floatproof gates (candidates/CANDIDATES-3.md §1). Run from crates/floatproof (the root Makefile does).
#
#   make verify       quick gate, about 85 s on 4 vCPU (cert-yy about 14 s of it);
#                     the link gate reads the pinned zmij 1.0.23 source from the
#                     cargo cache or static.crates.io (no network: it fails)
#   make cert-yy      the yyjson / yy_double.c certificates alone (part of verify)
#   make verify-full  verify + the real zmij/half/std/numpy oracles, the f64 corpus
#                     rebuild, the formatter differential, the zmij link in all six
#                     build configurations, other languages' printers on the
#                     corpus (needs crates.io and python3 with numpy + ml_dtypes)
#                     and the real xjb C++ harness (needs g++), and for the
#                     integer <-> float conversions all 2^32 32-bit arguments,
#                     z3 on the 36 queries and 11 mutants (z3 on PATH, else
#                     UNVERIFIED) and the compiler_builtins harness, the float80
#                     SwiftDtoa certificate and the real SwiftDtoa C/Swift link
#                     (swiftc optional), the harmless yy variants and the real
#                     yyjson / yy_double.c C code (needs git access to github.com
#                     and a C compiler, else UNVERIFIED; about 35 min on 4 vCPU in all)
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
XJB := $(RESEARCH)/xjb
CXX ?= g++

.PHONY: verify verify-full findings build no-unsafe wasm test exhaustive certs mutate pycheck corpus32 \
	render render-mutate render-py link-tokens link \
	corpus64 harness-cert harness-random harness-f32 harness-half harness-diff std-f16 numpy bench \
	link-all langs \
	cert-xjb mutate-xjb pycheck-xjb harness-xjb \
	cert-gouscale mutate-gouscale pycheck-gouscale harness-gouscale \
	cert-sqlite mutate-sqlite pycheck-sqlite harness-sqlite \
	cert-conv mutate-conv pycheck-conv smt-conv sample-conv exhaustive-conv z3-conv z3-mutate-conv harness-intconv \
	cert-swiftdtoa mutate-swiftdtoa pycheck-swiftdtoa cert-swiftdtoa-f80 harness-swiftdtoa \
	cert-yy yy-certs yy-mutate yy-pycheck yy-variants harness-yy

verify: build no-unsafe wasm test exhaustive certs mutate pycheck corpus32 \
	render render-mutate render-py link-tokens link \
	cert-xjb mutate-xjb pycheck-xjb \
	cert-gouscale mutate-gouscale pycheck-gouscale \
	cert-sqlite mutate-sqlite pycheck-sqlite \
	cert-conv mutate-conv pycheck-conv smt-conv sample-conv \
	cert-swiftdtoa mutate-swiftdtoa pycheck-swiftdtoa \
	cert-yy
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

# Gate 6a (xjb, PROOF.md section 9): re-derive the three xjb certificates
# (f64; f32 x86-64 and aarch64 digit formulas) and compare them byte for byte.
cert-xjb: build
	@$(BIN) xjb-cert check proofs

# Gate 6b: each of the 8 injected xjb defects must make certification fail.
mutate-xjb: build
	@$(BIN) xjb-cert mutate

# Gate 6c: independent Python re-derivation of the xjb certificates.
pycheck-xjb:
	@$(PY) tools/check_xjb_cert.py proofs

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

# Gate 6s (Swift's SwiftDtoa v2, SWIFTDTOA.md): the power-of-ten tables
# are re-extracted from the pinned Swift sources (C 6.2.4 and Swift 6.4.3 hold
# the same words), then the binary64 certificate is re-derived byte for byte
# (Theorem A: round trip + shortest on every finite double, both versions).
cert-swiftdtoa: build
	@$(PY) -I $(RESEARCH)/swiftdtoa/extract_tables.py --check
	@$(BIN) swiftdtoa-cert check proofs

# Gate 6t: each of the 6 injected defects in the binary64 model must be rejected.
mutate-swiftdtoa: build
	@$(BIN) swiftdtoa-cert mutate

# Gate 6u: independent Python re-derivation of the binary64 certificate (own
# transcription of SwiftDtoa.cpp, tables read from the pinned source) and of
# every 64th block of the float80 certificate (all of it in verify-full).
pycheck-swiftdtoa:
	@$(PY) -I tools/check_swiftdtoa.py proofs
	@$(PY) -I tools/check_swiftdtoa.py proofs --f80 --stride 64

# Gate 6j (SQLite 3.55.0, SQLITE.md): re-derive the REAL <-> TEXT certificate
# byte for byte (table facts, lemma W's premises per power, every printing
# section's 17-digit error bound and shortening cases, round trip of every
# finite double), lemma W exhaustively at small word sizes, and the
# cross-checks (random round trips, std on random and midpoint inputs). The
# table file is pinned by hash (re-extracted from SQLite in harness-sqlite).
cert-sqlite: build
	@echo "e32b9e26e5fe19e7927702335080cdbe585d18de2f7603d709f2b71d8356fcfb  data/sqlite_pow10.txt" | sha256sum -c --quiet
	@$(BIN) sqlite-cert check proofs

# Gate 6k: each of the 8 injected defects in the SQLite model must be rejected.
mutate-sqlite: build
	@$(BIN) sqlite-cert mutate proofs

# Gate 6l: independent Python re-derivation of the SQLite certificate.
pycheck-sqlite:
	@$(PY) -I tools/check_sqlite.py proofs

# Gate 6m (integer <-> float conversions, PROOF.md section 11): re-derive the
# case-split certificate of all 36 compiler_builtins 0.1.160 conversions
# (BDDs per class; model == specification and no debug-build overflow) and
# compare it byte for byte with proofs/conv/intconv.cert.
cert-conv: build
	@$(BIN) conv-cert check proofs/conv

# Gate 6n: each of the 11 injected defects (rounding, sticky and round bits,
# exponent, saturation bound, NaN, sign) must make some function fail.
mutate-conv: build
	@$(BIN) conv-cert mutate

# Gate 6o: independent Python re-derivation (own transcription, BDDs, specification).
pycheck-conv:
	@$(PY) -I tools/check_conv.py proofs

# Gate 6p: the committed z3 queries are what the transcription generates.
smt-conv: build
	@$(BIN) conv-cert smt-check proofs/conv

# Gate 6q: every 256th 32-bit argument of the 12 conversions that take 32 bits,
# model vs specification, digests as in proofs/conv/stride256.txt (the full
# sweep, proofs/conv/exhaustive32.txt, is exhaustive-conv in verify-full).
sample-conv: build
	@$(BIN) conv-cert exhaustive proofs/conv 256

# Gate 7: the f32 boundary-hard corpus is reproducible.
corpus32: build
	@mkdir -p $(TMP)/corpus
	@$(BIN) corpus $(TMP)/corpus f32 > /dev/null
	@cmp corpus/f32_hard.tsv $(TMP)/corpus/f32_hard.tsv && echo "gate: corpus/f32_hard.tsv reproduced"

# Gate 7a: the rendering certificate (PROOF.md §7). The class enumeration and
# its domain lemma are re-derived and every class template is compared byte for
# byte with proofs/zmij_render.cert.
render: build
	@$(BIN) zmij-render check proofs

# Gate 7b: each of the 3 injected rendering defects (exponent boundary off by
# one, zero fill missing, negative exponent sign) must change the certificate.
render-mutate: build
	@$(BIN) zmij-render mutate

# Gate 7c: an independent Python reading of the written rules reproduces the
# rendering certificate byte for byte.
render-py:
	@$(PY) tools/check_render.py proofs

# Gate 7d: token link (PROOF.md §8). Every token of zmij 1.0.23's to_decimal and
# its 6 helpers is accounted for by research/floatproof/link/align.txt; each
# entry is checked against src/zmij.rs.
link-tokens:
	@$(PY) -I $(RESEARCH)/link/token_link.py

# Gate 7e: compile the pinned zmij 1.0.23 source (x86_64 default build) and run
# it on the rendering classes, to_digits exhaustively, and every certificate
# decision point (S/K/I lines, gap windows); 0 differences and 0 missing.
link:
	@$(RESEARCH)/link/run.sh proofs sse2

# yy gates (OP-05): the yy certificates, PROOF.md section 13. Re-derive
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

verify-full: verify corpus64 harness-cert harness-random harness-f32 harness-half harness-diff std-f16 numpy bench \
	link-all langs harness-xjb harness-gouscale harness-sqlite exhaustive-conv z3-conv z3-mutate-conv harness-intconv \
	cert-swiftdtoa-f80 harness-swiftdtoa yy-variants harness-yy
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

# Gate 16: the real xjb C++ (14 builds, research/floatproof/xjb) prints the
# certified decimal in xjb's layout on every certificate value, the corpus,
# 1,250,000 random inputs and all 2^32 f32 (five builds); ftoa.cpp equals
# Python repr(); ftoa_json.cpp equals ECMAScript except for integers (".0").
harness-xjb:
	@if command -v $(CXX) >/dev/null 2>&1; then \
	  cd $(XJB) && $(CARGO) build -q --release --locked && \
	  target/release/floatproof-xjb-harness cert $(CURDIR)/proofs && \
	  target/release/floatproof-xjb-harness corpus $(CURDIR)/corpus && \
	  target/release/floatproof-xjb-harness random 1000000 && \
	  target/release/floatproof-xjb-harness pyrepr 1000000 $(CURDIR)/corpus && \
	  target/release/floatproof-xjb-harness ecma 1000000 $(CURDIR)/corpus && \
	  target/release/floatproof-xjb-harness f32 ftoa_sse2 ftoa_avx512 ftoa_arm json_sse2 ssr_ssse3; \
	else echo "harness-xjb: UNVERIFIED (no C++ compiler $(CXX))"; fi

# Gate 17: real Go (go1.27.5 via GOTOOLCHAIN; source files pinned by hash)
# prints and parses every certificate value, 6,000,000 random lines and all
# positive finite f32 as the model does (UNVERIFIED without go; ~5 min).
harness-gouscale: build
	@sh $(RESEARCH)/gouscale/run_go.sh $(abspath $(BIN)) $(CURDIR)/proofs full

# Gate 6v (SwiftDtoa): re-derive the float80 certificate (all 32,767 exponent
# fields) byte for byte in Rust (about 25 s on 4 vCPU) and Python (35 s).
cert-swiftdtoa-f80: build
	@$(BIN) swiftdtoa-cert check proofs f80
	@$(PY) -I tools/check_swiftdtoa.py proofs --f80

# Gate 6w (SwiftDtoa): the pinned SwiftDtoa.cpp built with g++ prints the
# model's text on every certificate input (1,690,092) and 1,000,000 random
# inputs per format; with swiftc (6.4.3) on PATH or in SWIFTC, Double.description
# of the Swift port is compared on the binary64 lines too.
SWIFTC ?= swiftc
harness-swiftdtoa: build
	@if command -v $(CXX) >/dev/null 2>&1; then \
	  mkdir -p $(TMP)/swiftdtoa && \
	  CXX=$(CXX) $(RESEARCH)/swiftdtoa/c/build.sh $(TMP)/swiftdtoa/c >/dev/null && \
	  if command -v $(SWIFTC) >/dev/null 2>&1; then \
	    $(SWIFTC) -O $(RESEARCH)/swiftdtoa/swift/main.swift -o $(TMP)/swiftdtoa/swift && \
	    $(PY) -I $(RESEARCH)/swiftdtoa/link.py $(abspath $(BIN)) --cc $(TMP)/swiftdtoa/c --swift $(TMP)/swiftdtoa/swift; \
	  else \
	    echo "harness-swiftdtoa: Swift 6.4.3 part UNVERIFIED (no swiftc)"; \
	    $(PY) -I $(RESEARCH)/swiftdtoa/link.py $(abspath $(BIN)) --cc $(TMP)/swiftdtoa/c; \
	  fi; \
	else echo "harness-swiftdtoa: UNVERIFIED (no C++ compiler $(CXX))"; fi
# Gate 22 (OP-05): the real C code. Fetch the pinned yyjson 0.13.0 and
# yy_double.c sources (SHA-256 checked), compile them unmodified, then: both C
# pow10 tables == the model's; every value the yy certificates name (C == model,
# C == certified digits, writer text parses back); 1,000,000 seeded random f64
# through both C versions; all 2^31 positive finite f32 through yyjson's f32
# path == model. Prints UNVERIFIED without network access or a C compiler.
harness-yy: build
	@CARGO=$(CARGO) CC=$(CC) $(HARNESS_C)/run.sh $(CURDIR)/proofs

bench: $(HBIN)/floatproof-harness
	@cd $(HARNESS) && target/release/floatproof-harness bench

# Gate 16: the zmij link in the other five build configurations (SSE4.1 shuffle
# writer, portable scalar code, opt-level "s" tables, and their combinations).
link-all:
	@$(RESEARCH)/link/run.sh proofs sse41 portable opt-s sse41-opt-s portable-opt-s

# Gate 17: Go (3 pinned toolchains), Node, CPython, Java and libstdc++ printers on
# both corpora, compared with research/floatproof/oracles/langs/RESULTS.md. A
# printer that cannot run here makes the gate fail as UNVERIFIED, never pass.
langs:
	@$(RESEARCH)/oracles/langs/run.sh corpus $(TMP)/langs

# Gate 19: all 2^32 arguments of the 12 conversions that take 32 bits
# (model vs specification, digests in proofs/conv/exhaustive32.txt; ~6 min).
exhaustive-conv: build
	@$(BIN) conv-cert exhaustive proofs/conv

# Gate 20: z3 on the 36 committed queries: both check-sat unsat (~4 min),
# then each injected defect gives a sat query (~6 min). UNVERIFIED without z3.
z3-conv:
	@$(PY) -I tools/run_z3_conv.py proofs/conv
z3-mutate-conv: build
	@$(PY) -I tools/run_z3_conv.py proofs/conv --mutants $(abspath $(BIN))

# Gate 21: the pinned compiler_builtins 0.1.160 crate, the toolchain's own
# symbols and `as` (x86-64 instructions for 64-bit and narrower) against the
# model and the specification: every certificate boundary argument and
# 100,000,000 random arguments per function (research/floatproof/intconv).
harness-intconv:
	@sh $(RESEARCH)/intconv/run.sh

findings:
	cd $(HARNESS) && $(CARGO) build -q --release --locked --bins
	gzip -dc corpus/f64_hard.tsv.gz > $(TMP)-f64.tsv && cd $(HARNESS) && target/release/lexical_corpus $(TMP)-f64.tsv
	cd $(HARNESS) && target/release/lexical_f32
	cd $(HARNESS) && target/release/teju_f32

# Gate 18: real SQLite 3.55.0 (amalgamation pinned by SHA3, built twice: default
# and SQLITE_DISABLE_INTRINSIC) prints and reads every certificate value, the
# f64 corpus, 10,000,000 random values and 100,000,000 random decimal strings
# as the model does (UNVERIFIED without a C compiler or the download; ~50 s).
harness-sqlite: build
	@sh $(RESEARCH)/sqlite/run.sh $(abspath $(BIN)) $(CURDIR)/proofs
