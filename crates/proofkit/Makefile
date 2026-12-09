# proofkit gate. Run from the repository root as `make verify.proofkit`, or
# here as `make verify`.
#
# verify (quick, no network; under a minute):
#   hygiene   forbid(unsafe_code) in the library and the binary, no `unsafe`
#             in src/. The root gate (scripts/hygiene.sh, bundle rule) checks
#             that every dependency is a crate of this workspace.
#   wasm      the library builds for wasm32-unknown-unknown (the playground
#             and other embedders use it without the command line)
#   test      cargo test --release:
#             - oracle: on tens of thousands of generated inputs every verdict
#               equals the judgement of the engine behind it (the adapter adds
#               wording, never judgement).
#             - robustness: hostile bytes never panic a check; every report is
#               printable (no control or direction-override characters) and
#               valid JSON; every canonical form offered is itself consistent
#               and its own canonical form.
#             - documented: codecs round-trip and hit known answers; the
#               command line keeps its exit statuses, JSON shape and messages;
#               every console example in README.md reproduces byte for byte.
#
# verify-full is the same gate: the engines' own verify-full targets re-derive
# their oracles from the real parsers.

SHELL := /bin/bash
CARGO ?= cargo
ROOT := ../..

.PHONY: verify verify-full hygiene wasm test

verify: hygiene wasm test

hygiene:
	@grep -qx '#!\[forbid(unsafe_code)\]' src/lib.rs || { echo 'proofkit: src/lib.rs is missing #![forbid(unsafe_code)]'; exit 1; }
	@grep -qx '#!\[forbid(unsafe_code)\]' src/main.rs || { echo 'proofkit: src/main.rs is missing #![forbid(unsafe_code)]'; exit 1; }
	@! grep -rnE '\bunsafe[[:space:]]*(\{|fn\b|impl\b|trait\b|extern\b)' src --include=*.rs || { echo 'proofkit: unsafe in src/'; exit 1; }
	@echo 'proofkit: forbid(unsafe_code), no unsafe blocks'

wasm:
	$(CARGO) build -q -p proofkit --lib --target wasm32-unknown-unknown
	@echo 'proofkit: library builds for wasm32-unknown-unknown'

LOG := $(ROOT)/target/proofkit-test.log
test:
	@mkdir -p $(ROOT)/target
	$(CARGO) test -q --release -p proofkit -- --nocapture > $(LOG) 2>&1 || { tail -60 $(LOG); exit 1; }
	@grep -oE '(oracle|robustness|documented):.*' $(LOG)

verify-full: verify
