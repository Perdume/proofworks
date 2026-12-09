# ignorespec gate. Run from the repository root as `make verify.ignorespec`,
# or here as `make verify`.
#
# verify (quick, no network, no oracles; about 40 s on 4 vCPU from a cold
# build, under 10 s warm):
#   hygiene   no_std + alloc, forbid(unsafe_code), no `unsafe` anywhere in src/
#             (zero external dependencies is checked by the root Makefile)
#   wasm      the library builds for wasm32-unknown-unknown without std
#   test      cargo test --release: unit tests (incl. the hash lookup against a
#             plain scan), the 32 SPEC.md examples, spec/cases (2,929 cases
#             with git's recorded answers: flat, hierarchies, ignoreCase, odd
#             bytes, 2.52 prefix rule, git 2.43 legacy, FINDINGS reproducers),
#             550 working trees on disk through `ignorespec check`, spec/glob
#             (bash 5.3's recorded expansions; the per-path matcher checked
#             against the expansion) and 946 of them on disk through
#             `ignorespec glob`
#
# verify-full (needs a C toolchain, python3 + pip, node + npm, go, cargo, and
# the network on the first oracle build; about 3 min after `oracles`):
#   oracles   build git 2.56.1 and 2.43.0 from source, the pinned libraries,
#             the harnesses and the kernel benchmark data into $(ORACLES)
#   recheck   git 2.56.1 still gives every recorded answer in spec/cases,
#             git 2.43.0 every answer in spec/cases/legacy
#   spec      every SPEC.md example still has git's answer (both versions)
#   fresh     FRESH_N cases per profile (5 profiles, 20,000 by default) from
#             seeds never recorded, answered by git 2.56.1: 0 mismatches
#   cli       `ignorespec check/ls` against `git check-ignore/ls-files` on
#             CLI_N fresh repositories per profile (SHA-1 and SHA-256, index
#             v2/v3/v4, tracked files), with git 2.56.1 and 2.43.0: identical bytes
#   findings  every FINDINGS.md reproducer: git gives the recorded answer and
#             each of the 14 other implementations its recorded answer
#   bench     Linux 6.19: 398 .gitignore files x 100,000 paths; ignorespec at
#             least as fast as the `ignore` crate, same answers as git
# and for the glob layer (GLOB.md), with bash 5.3 + patches built from source:
#   glob-recheck   bash 5.3 still gives every recorded answer in spec/glob
#   glob-fresh     GLOB_FRESH_N random words (full profile) + half as many
#                  portable ones from a fresh seed, answered by bash: 0 mismatches
#   glob-cli       GLOB_CLI_N fresh trees on disk: `ignorespec glob -z` against
#                  bash itself in the same directory, identical words
#   glob-findings  every glob reproducer of FINDINGS.md: bash gives the recorded
#                  answer and each library its recorded answer
# glob-diff (not part of verify-full) reprints the table of FINDINGS.md: 17
# library configurations against bash on spec/glob/portable.txt.

SHELL := /bin/bash
CARGO ?= cargo
PY ?= python3
ROOT := ../..
R := $(ROOT)/research/ignorespec
ORACLES ?= /tmp/ignorespec-oracles
export ORACLES
GIT := $(ORACLES)/git-2.56.1/bin/git
GIT_OLD := $(ORACLES)/git-2.43.0/bin/git
BIN := $(ROOT)/target/release/ignorespec
FRESH_SEED ?= 20261209
FRESH_N ?= 4000
CLI_N ?= 200
JOBS ?= $(shell nproc)
BASH53 := $(ORACLES)/bash-5.3/bin/bash
G := $(R)/glob
GLOB_FRESH := /tmp/ignorespec-fresh-glob
GLOB_FRESH_N ?= 4000
GLOB_CLI_N ?= 1000

.PHONY: verify verify-full hygiene wasm test oracles recheck spec fresh cli findings bench bin \
	glob-recheck glob-fresh glob-cli glob-findings glob-diff

verify: hygiene wasm test

hygiene:
	@grep -qx '#!\[no_std\]' src/lib.rs || { echo 'ignorespec: src/lib.rs is not #![no_std]'; exit 1; }
	@grep -qx '#!\[forbid(unsafe_code)\]' src/lib.rs || { echo 'ignorespec: missing #![forbid(unsafe_code)]'; exit 1; }
	@! grep -rnw unsafe src --include=*.rs | grep -v 'forbid(unsafe_code)' | grep -v '^src/lib.rs:[0-9]*://!.*no `unsafe`' || { echo 'ignorespec: unsafe in src/'; exit 1; }
	@echo 'ignorespec: no_std, forbid(unsafe_code), no unsafe blocks'

wasm:
	$(CARGO) build -q -p ignorespec --lib --no-default-features --target wasm32-unknown-unknown
	@echo 'ignorespec: wasm32-unknown-unknown no_std build ok'

LOG := $(ROOT)/target/ignorespec-test.log
test:
	@mkdir -p $(ROOT)/target
	$(CARGO) test -q --release -p ignorespec -- --nocapture > $(LOG) 2>&1 || { tail -60 $(LOG); exit 1; }
	@grep -oE '(conformance|cli): .*' $(LOG)

verify-full: verify oracles bin recheck spec fresh cli findings bench glob-recheck glob-fresh glob-cli glob-findings

oracles:
	$(R)/build-oracles.sh

bin:
	$(CARGO) build -q --release -p ignorespec

recheck:
	$(PY) $(R)/recheck.py --git $(GIT) --jobs $(JOBS) spec/cases/*.txt
	$(PY) $(R)/recheck.py --git $(GIT_OLD) --jobs $(JOBS) spec/cases/legacy/*.txt

spec:
	$(PY) $(R)/spec_fill.py SPEC.md --git $(GIT) --legacy-git $(GIT_OLD) --check

FRESH := /tmp/ignorespec-fresh
fresh: bin
	@rm -rf $(FRESH) && mkdir -p $(FRESH)
	@for p in flat hier icase bytes prefix; do \
	  $(PY) $(R)/gen.py --profile $$p --seed $(FRESH_SEED) --n $(FRESH_N) --jobs $(JOBS) --git $(GIT) --out $(FRESH)/$$p.txt > /dev/null || exit 1; \
	done
	@out=$$($(BIN) conform $(FRESH)/*.txt); echo "fresh (git 2.56.1, seed $(FRESH_SEED)): $$out"; \
	  [[ "$$out" == *"mismatching cases 0" ]]

cli: bin
	$(PY) $(R)/cli_diff.py --bin $(BIN) --git $(GIT) --n $(CLI_N) --seed $(FRESH_SEED)
	$(PY) $(R)/cli_diff.py --bin $(BIN) --git $(GIT_OLD) --n $$(( $(CLI_N) / 2 )) --seed $(FRESH_SEED)

findings:
	set -o pipefail; $(PY) $(R)/findings/findings.py --git $(GIT) --strict check | tail -2

KERNEL := $(ORACLES)/kernel
bench:
	@cd $(KERNEL)/tree && { [ -d .git ] || $(GIT) init -q .; } && \
	  HOME=/nonexistent XDG_CONFIG_HOME=/nonexistent GIT_CONFIG_NOSYSTEM=1 \
	  $(GIT) check-ignore --stdin < ../paths.txt > ../git-ignored.txt || [ $$? = 1 ]
	$(ORACLES)/bin/ignorespec-bench $(KERNEL)/tree $(KERNEL)/paths.txt 5 $(KERNEL)/git-ignored.txt

glob-recheck:
	$(PY) -I $(G)/bashoracle.py recheck --bash $(BASH53) spec/glob/*.txt $(G)/findings/repros.txt

glob-fresh: bin
	@rm -rf $(GLOB_FRESH) && mkdir -p $(GLOB_FRESH)
	@$(PY) -I $(G)/bashoracle.py gen --seed $(FRESH_SEED) --n $(GLOB_FRESH_N) --jobs $(JOBS) \
	  --bash $(BASH53) --out $(GLOB_FRESH)/full.txt 2> /dev/null
	@$(PY) -I $(G)/bashoracle.py gen --profile portable --seed $(FRESH_SEED) --n $$(( $(GLOB_FRESH_N) / 2 )) \
	  --jobs $(JOBS) --bash $(BASH53) --out $(GLOB_FRESH)/portable.txt 2> /dev/null
	@out=$$($(BIN) conform-glob $(GLOB_FRESH)/*.txt); echo "glob fresh (bash 5.3, seed $(FRESH_SEED)): $$out"; \
	  [[ "$$out" == *"mismatching cases 0" ]]

glob-cli: bin
	$(PY) -I $(G)/bashoracle.py cli --bin $(BIN) --bash $(BASH53) --seed $(FRESH_SEED) --n $(GLOB_CLI_N) --jobs $(JOBS)

glob-findings:
	set -o pipefail; $(PY) -I $(G)/findings/check.py | tail -1

glob-diff:
	$(PY) -I $(G)/diff.py spec/glob/portable.txt
