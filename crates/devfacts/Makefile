# devfacts gate. Run from the repository root as `make verify.devfacts`, or
# here as `make verify`.
#
# verify (quick, no network; needs git and python3 on PATH; about 20 s warm):
#   hygiene   forbid(unsafe_code) in the library and the binary, no `unsafe`
#             in src/. The root gate (scripts/hygiene.sh, bundle rule) checks
#             that every dependency is a crate of this workspace.
#   test      cargo test --release:
#             - oracle: gitignore_check against `git check-ignore -v -n
#               --no-index` + `git ls-files` on random working trees;
#               gitignore_whatif against `git ls-files -o -i --exclude-standard`
#               on a copy with the edit written; ignorespec's recorded git
#               answers, ecfg's EditorConfig-core corpus and codeowners'
#               hmarr/codeowners corpus replayed through the tools on disk
#             - oracle (patches): patchguard's 2,300-case drift benchmark x 3
#               patch kinds through patch_apply = engine verdicts, applied bytes
#               = the recorded git apply 2.43 results, tallies = patchguard's
#               bench/BENCH.md; 2,850 drift runs = `patchguard apply --check
#               --json` (the CLI is built first, PATCHGUARD_BIN), every applied
#               run = live `git apply` bytes, diff_unique = `patchguard diff`;
#               a `git diff -M -C` multi-file patch leaves git apply's tree
#             - contract: every structured result matches its outputSchema,
#               every schema stays in mcpserve's validator subset, the root
#               cannot be left, whatif writes nothing, the binary speaks MCP
#               over stdio, the command line keeps its exit statuses, every
#               console example in README.md reproduces byte for byte;
#               patch_apply writes all files or none, refuses `..`, absolute
#               paths, .git and symbolic links, and 3,000 mutated patches cause
#               no internal error, no write outside the root, no partial write
# No wasm32 build: the tools read the file system and the binary serves
# stdio, so the crate is std-only by design (the engines it wraps keep their
# own wasm32 gates).
#
# verify-full: the git oracles again on ten times as many trees and edits,
# from a seed never recorded (the current hour unless ORACLE_SEED is given).

SHELL := /bin/bash
CARGO ?= cargo
ROOT := ../..
ORACLE_SEED ?= $(shell date +%Y%m%d%H)

.PHONY: verify verify-full hygiene tools test oracle-full

verify: hygiene tools test

hygiene:
	@grep -qx '#!\[forbid(unsafe_code)\]' src/lib.rs || { echo 'devfacts: src/lib.rs is missing #![forbid(unsafe_code)]'; exit 1; }
	@grep -qx '#!\[forbid(unsafe_code)\]' src/main.rs || { echo 'devfacts: src/main.rs is missing #![forbid(unsafe_code)]'; exit 1; }
	@! grep -rnE '\bunsafe[[:space:]]*(\{|fn\b|impl\b|trait\b|extern\b)' src --include=*.rs || { echo 'devfacts: unsafe in src/'; exit 1; }
	@echo 'devfacts: forbid(unsafe_code), no unsafe blocks'

tools:
	@command -v git >/dev/null || { echo 'devfacts: the oracle tests need git on PATH'; exit 1; }
	@command -v python3 >/dev/null || { echo 'devfacts: the README examples need python3 on PATH'; exit 1; }

LOG := $(ROOT)/target/devfacts-test.log
test:
	@mkdir -p $(ROOT)/target
	$(CARGO) build -q --release -p patchguard --bin patchguard
	PATCHGUARD_BIN=$(abspath $(ROOT)/target/release/patchguard) $(CARGO) test -q --release -p devfacts -- --nocapture > $(LOG) 2>&1 || { tail -60 $(LOG); exit 1; }
	@grep -oE '(oracle|documented|protocol|contract):.*' $(LOG)

verify-full: verify oracle-full

FULL_LOG := $(ROOT)/target/devfacts-oracle-full.log
oracle-full:
	DEVFACTS_ORACLE_SEED=$(ORACLE_SEED) DEVFACTS_ORACLE_REPOS=600 DEVFACTS_ORACLE_EDITS=2000 \
	  $(CARGO) test -q --release -p devfacts --test gitignore_oracle -- --nocapture > $(FULL_LOG) 2>&1 || { tail -60 $(FULL_LOG); exit 1; }
	@grep -oE 'oracle:.*' $(FULL_LOG)
