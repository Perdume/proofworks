# srscert gate. Run from the repository root as `make verify.srscert`, or here as
# `make verify`.
#
# verify (quick, no network, a few seconds):
#   hygiene   no_std, forbid(unsafe_code), no `unsafe` in src/
#   wasm      the library builds for wasm32-unknown-unknown without std
#   test      cargo test --release: every committed certificate passes, the generated
#             systems equal the rules printed in Yolcu-Aaronson-Heule, and broken
#             certificates (dropped step, wrong claim, extra rule, non-strict removal,
#             non-monotone entry, -inf in a natural step, overflow, wrong arithmetic,
#             a non-terminating 3n-1 system) are rejected
#   certs     `srscert check` on research/collatz/srs/certs/*.cert, printing each theorem
#
# verify-full also re-runs the independent Python checker on every certificate,
# re-derives the residue-graph classification (research/collatz/srs/graph.py), and checks
# that lean/Srscert/Avoid.lean is what research/collatz/srs/lean_gen.py generates from
# graph-claims.txt (the Lean build itself is `make lean` at the root).

SHELL := /bin/bash
CARGO ?= cargo
ROOT := ../..
RES := $(ROOT)/research/collatz/srs
BIN := $(ROOT)/target/release/srscert

.PHONY: verify verify-full hygiene wasm test certs pycheck graph leangen

verify: hygiene wasm test certs

hygiene:
	@grep -qx '#!\[no_std\]' src/lib.rs || { echo 'srscert: src/lib.rs is not #![no_std]'; exit 1; }
	@grep -qx '#!\[forbid(unsafe_code)\]' src/lib.rs || { echo 'srscert: missing #![forbid(unsafe_code)]'; exit 1; }
	@! grep -rnw unsafe src --include=*.rs || { echo 'srscert: unsafe in src/'; exit 1; }
	@echo 'srscert: no_std, forbid(unsafe_code), no unsafe blocks'

wasm:
	$(CARGO) build -q -p srscert --lib --no-default-features --target wasm32-unknown-unknown
	@echo 'srscert: wasm32-unknown-unknown no_std build ok'

LOG := $(ROOT)/target/srscert-test.log
test:
	@mkdir -p $(ROOT)/target
	$(CARGO) test -q --release -p srscert -- --nocapture > $(LOG) 2>&1 || { tail -60 $(LOG); exit 1; }
	@grep -oE '(certs: [0-9]+ certificates verified|documented:.*|graph: [0-9]+ claims.*)' $(LOG)
	@grep -c '^rejects:' $(LOG) | sed 's/^/srscert: broken certificates rejected: /'

CHECKLOG := $(ROOT)/target/srscert-check.log
certs:
	$(CARGO) build -q --release -p srscert
	@$(BIN) check $(RES)/certs/*.cert > $(CHECKLOG) || { grep FAIL $(CHECKLOG); exit 1; }
	@grep -c '^OK' $(CHECKLOG) | sed 's/^/srscert: certificates OK: /'

verify-full: verify pycheck graph leangen

pycheck:
	python3 $(RES)/pycheck.py $(RES)/certs/*.cert

graph:
	python3 $(RES)/graph.py 4 > $(ROOT)/target/srscert-graph4.txt
	test "$$(grep -v HARD $(ROOT)/target/srscert-graph4.txt | awk '{print $$2}' | tr '\n' ' ')" = "6 12 "
	@echo 'srscert: graph classification, single classes mod 16: EASY exactly {6, 12}'

leangen:
	python3 $(RES)/lean_gen.py 2>/dev/null | diff -q - $(ROOT)/lean/Srscert/Avoid.lean
	@echo 'srscert: lean/Srscert/Avoid.lean matches lean_gen.py output (43 theorems)'
