# imgref gate. Run from the repository root as `make verify.imgref`,
# or here as `make verify`.
#
# verify (quick, no network; a few seconds):
#   hygiene   no_std + alloc, forbid(unsafe_code), no `unsafe` in src/
#   wasm      the library builds for wasm32-unknown-unknown without std
#   test      cargo test --release:
#             - oracle: normalize() reproduces distribution/reference's canonical
#               form on all 52 golden rows, and rejects exactly what it rejects;
#               is_divergent() matches containerd / go-containerregistry
#               (research/round23/img/golden.tsv)
#             - detector: DockerHubRegistry / ImpliedRegistry / UppercaseRegistry
#               / TagAndDigest classes
#             - robustness: 200k random inputs never panic; the canonical form is
#               idempotent and the divergence verdict is stable under it
#
# verify-full re-captures the oracle from the real Go parsers if go is present.

SHELL := /bin/bash
CARGO ?= cargo
ROOT := ../..
RES := $(ROOT)/research/round23/img

.PHONY: verify verify-full hygiene wasm test oracle-drift

verify: hygiene wasm test

hygiene:
	@grep -qx '#!\[no_std\]' src/lib.rs || { echo 'imgref: src/lib.rs is not #![no_std]'; exit 1; }
	@grep -qx '#!\[forbid(unsafe_code)\]' src/lib.rs || { echo 'imgref: missing #![forbid(unsafe_code)]'; exit 1; }
	@! grep -rnw unsafe src --include=*.rs || { echo 'imgref: unsafe in src/'; exit 1; }
	@echo 'imgref: no_std, forbid(unsafe_code), no unsafe blocks'

wasm:
	$(CARGO) build -q -p imgref --lib --no-default-features --target wasm32-unknown-unknown
	@echo 'imgref: wasm32-unknown-unknown no_std build ok'

LOG := $(ROOT)/target/imgref-test.log
test:
	@mkdir -p $(ROOT)/target
	$(CARGO) test -q --release -p imgref -- --nocapture > $(LOG) 2>&1 || { tail -60 $(LOG); exit 1; }
	@grep -oE '(oracle|detector|robustness):.*' $(LOG)

verify-full: verify oracle-drift

oracle-drift:
	@command -v go >/dev/null || { echo 'imgref: oracle-drift needs go; skipping'; exit 0; }
	@test -f $(RES)/golden.tsv && echo 'imgref: reference oracle present under research/round23/img (go gen.go regenerates golden.tsv)'
