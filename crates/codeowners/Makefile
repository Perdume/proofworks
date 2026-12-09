# codeowners gate. Run from the repository root as `make verify.codeowners`,
# or here as `make verify`.
#
# verify (quick, no network; a few seconds):
#   hygiene   no_std + alloc, forbid(unsafe_code), no `unsafe` in src/
#   wasm      the library builds for wasm32-unknown-unknown without std
#   test      cargo test --release:
#             - oracle: owners() == github.com/hmarr/codeowners (GitHub dialect)
#               and codeowners-utils / the `ignore` engine (gitignore dialect)
#               on 5352 cases across 461 CODEOWNERS files (307 dialect-divergent),
#               and the divergence flag coincides with oracle disagreement
#               (research/round26)
#             - robustness: 120k random files parse without panic; 120k random
#               rulesets resolve deterministically with a consistent flag
#
# verify-full also runs oracle-drift (scripts/oracle-drift.sh codeowners): the pinned
# oracle re-derives the committed corpus in a scratch directory and any byte
# difference fails (exit 1); an oracle that cannot run here fails as
# UNVERIFIED (exit 2). Pins: scripts/oracle-pins.env and the lockfiles under
# research/; table in research/ORACLES.md.

SHELL := /bin/bash
CARGO ?= cargo
ROOT := ../..
RES := $(ROOT)/research/round26/co

.PHONY: verify verify-full hygiene wasm test oracle-drift

verify: hygiene wasm test

hygiene:
	@grep -qx '#!\[no_std\]' src/lib.rs || { echo 'codeowners: src/lib.rs is not #![no_std]'; exit 1; }
	@grep -qx '#!\[forbid(unsafe_code)\]' src/lib.rs || { echo 'codeowners: missing #![forbid(unsafe_code)]'; exit 1; }
	@! grep -rnw unsafe src --include=*.rs || { echo 'codeowners: unsafe in src/'; exit 1; }
	@echo 'codeowners: no_std, forbid(unsafe_code), no unsafe blocks'

wasm:
	$(CARGO) build -q -p codeowners --lib --no-default-features --target wasm32-unknown-unknown
	@echo 'codeowners: wasm32-unknown-unknown no_std build ok'

LOG := $(ROOT)/target/codeowners-test.log
test:
	@mkdir -p $(ROOT)/target
	$(CARGO) test -q --release -p codeowners -- --nocapture > $(LOG) 2>&1 || { tail -60 $(LOG); exit 1; }
	@grep -oE '(oracle|divergence|robustness):.*' $(LOG)

verify-full: verify oracle-drift

oracle-drift:
	@$(ROOT)/scripts/oracle-drift.sh codeowners
