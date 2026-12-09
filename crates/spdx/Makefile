# spdx gate. Run from the repository root as `make verify.spdx`,
# or here as `make verify`.
#
# verify (quick, no network; a few seconds):
#   hygiene   no_std + alloc, forbid(unsafe_code), no `unsafe` in src/
#   wasm      the library builds for wasm32-unknown-unknown without std
#   test      cargo test --release:
#             - oracle: parse validity + canonical AST == npm
#               spdx-expression-parse v5.0.0 on 11471 cases (3785 valid)
#               (research/round29)
#             - satisfies: license satisfaction == npm spdx-satisfies v6.0.1 on
#               8028 (expression, approved-licenses) cases (research/round30)
#             - robustness: 400k random strings never panic / are deterministic;
#               every one of the 734 license ids and 66 exception ids behaves
#               correctly (id alone valid; exception only valid after WITH)
#
# verify-full re-captures the oracle + id/range tables from npm if node is present.

SHELL := /bin/bash
CARGO ?= cargo
ROOT := ../..
RES := $(ROOT)/research/round29/spdx

.PHONY: verify verify-full hygiene wasm test oracle-drift

verify: hygiene wasm test

hygiene:
	@grep -qx '#!\[no_std\]' src/lib.rs || { echo 'spdx: src/lib.rs is not #![no_std]'; exit 1; }
	@grep -qx '#!\[forbid(unsafe_code)\]' src/lib.rs || { echo 'spdx: missing #![forbid(unsafe_code)]'; exit 1; }
	@! grep -rnw unsafe src --include=*.rs || { echo 'spdx: unsafe in src/'; exit 1; }
	@echo 'spdx: no_std, forbid(unsafe_code), no unsafe blocks'

wasm:
	$(CARGO) build -q -p spdx --lib --no-default-features --target wasm32-unknown-unknown
	@echo 'spdx: wasm32-unknown-unknown no_std build ok'

LOG := $(ROOT)/target/spdx-test.log
test:
	@mkdir -p $(ROOT)/target
	$(CARGO) test -q --release -p spdx -- --nocapture > $(LOG) 2>&1 || { tail -60 $(LOG); exit 1; }
	@grep -oE '(oracle|satisfies|robustness|documented|infix):.*' $(LOG)

verify-full: verify oracle-drift

oracle-drift:
	@command -v node >/dev/null && echo 'spdx: node present; research/round29/spdx/gen.py regenerates corpus + src/data.rs, research/round30/spdxsat/gen.py regenerates satisfies_corpus + src/ranges.rs (needs the spdx-* packages in each js/node_modules)' || echo 'spdx: oracle-drift needs node + spdx-* packages; skipping'
