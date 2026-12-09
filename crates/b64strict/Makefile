# b64strict gate. Run from the repository root as `make verify.b64strict`, or here as
# `make verify`.
#
# verify (quick, no network, no oracles; about 40 s on 4 vCPU from a cold build, 15 s warm):
#   hygiene   no_std, forbid(unsafe_code), no `unsafe` anywhere in src/
#             (zero external dependencies is checked by the root Makefile)
#   wasm      the library builds for wasm32-unknown-unknown without std, with and without alloc
#   test      cargo test --release:
#             - bijection: decode and encode are inverse bijections for all four codecs:
#               every class string of length 0..=4 (20,456,441 per codec) and every byte
#               string of length 0..=3 (16,843,009), reduced multi-quantum strings of length
#               5..=8, random encodings and edits; the constant-time path equals the table path
#             - models: the 25 decoder models reproduce the recorded real runtimes on all
#               614,181 corpus strings (tests/data/oracle-record.tsv, 0 mismatches)
#             - canonical_models: exactly one model (Ruby strict_decode64) is canonical
#             - findings, lint, doc (LENIENCY.md current), cli; the README example runs
#
# verify-full (needs python3, go, node, java, ruby, php, perl; no network):
#   record    re-run the seven real runtimes over the corpus; the digests must equal
#             tests/data/oracle-record.tsv byte for byte (detects runtime drift)
#   spellings recount the spellings of f / fo / foo per decoder (20,456,441 strings);
#             must equal research/b64strict/spellings.txt
#   deep      the bijection test with multi-quantum class strings up to length 12 and 10x the
#             random cases

SHELL := /bin/bash
.SHELLFLAGS := -o pipefail -c
CARGO ?= cargo
PY ?= python3
ROOT := ../..
R := $(ROOT)/research/b64strict
GATE := /tmp/b64strict-gate

.PHONY: verify verify-full hygiene wasm test record spellings deep

verify: hygiene wasm test

hygiene:
	@grep -qx '#!\[no_std\]' src/lib.rs || { echo 'b64strict: src/lib.rs is not #![no_std]'; exit 1; }
	@grep -qx '#!\[forbid(unsafe_code)\]' src/lib.rs || { echo 'b64strict: missing #![forbid(unsafe_code)]'; exit 1; }
	@! grep -rnw unsafe src --include=*.rs | grep -v 'forbid(unsafe_code)' || { echo 'b64strict: unsafe in src/'; exit 1; }
	@echo 'b64strict: no_std, forbid(unsafe_code), no unsafe blocks'

wasm:
	$(CARGO) build -q -p b64strict --lib --no-default-features --target wasm32-unknown-unknown
	$(CARGO) build -q -p b64strict --lib --no-default-features --features alloc --target wasm32-unknown-unknown
	@echo 'b64strict: wasm32-unknown-unknown builds ok (core, and core + alloc)'

LOG := $(ROOT)/target/b64strict-test.log
test:
	@mkdir -p $(ROOT)/target
	$(CARGO) test -q --release -p b64strict -- --nocapture > $(LOG) 2>&1 || { tail -60 $(LOG); exit 1; }
	@grep -ohE '(bijection|models|canonical|lint|doc|cli): .*' $(LOG) | grep -v ' no; ' | sort -u
	@grep -qE '^models: 25 decoders reproduce the recorded runtimes on all [0-9]+ corpus strings \([0-9]+ blocks, 0 mismatches\)$$' $(LOG) \
	  || { echo 'b64strict: model summary missing'; exit 1; }
	@! grep -q 'test result: FAILED' $(LOG)
	@$(CARGO) run -q --release -p b64strict --example readme

verify-full: verify record spellings deep

record:
	@rm -rf $(GATE) && mkdir -p $(GATE)/oracle
	$(CARGO) run -q --release -p b64strict --example corpus -- $(GATE)/corpus.hex
	$(PY) $(R)/record.py run $(GATE)/corpus.hex $(GATE)/oracle
	$(PY) $(R)/record.py digest $(GATE)/oracle $(GATE)/record.tsv
	@cmp -s $(GATE)/record.tsv tests/data/oracle-record.tsv \
	  || { echo 'b64strict: real runtimes differ from tests/data/oracle-record.tsv (runtime drift?); see record.py diff'; exit 1; }
	@echo 'b64strict: the real runtimes reproduce the recorded digests on every corpus string'

spellings:
	$(CARGO) run -q --release -p b64strict --example spellings > $(GATE)-spellings.txt
	@diff -u $(R)/spellings.txt $(GATE)-spellings.txt && echo 'b64strict: spellings table unchanged'

deep:
	B64STRICT_DEEP=1 $(CARGO) test -q --release -p b64strict --test bijection -- --nocapture 2>&1 | grep -E '^bijection:|test result'
