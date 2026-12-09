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
#               hmarr/codeowners corpus replayed through the tools on disk;
#               date_format against datefmt's recorded runs of java.time,
#               SimpleDateFormat, ICU4J, date-fns, glibc, CPython, Ruby and
#               PHP (267,932 outputs, through `renders` and `other_dialects`)
#             - contract: every structured result matches its outputSchema,
#               every schema stays in mcpserve's validator subset, the root
#               cannot be left, whatif writes nothing, the binary speaks MCP
#               over stdio, the command line keeps its exit statuses, every
#               console example in README.md reproduces byte for byte
# No wasm32 build: the tools read the file system and the binary serves
# stdio, so the crate is std-only by design (the engines it wraps keep their
# own wasm32 gates).
#
# verify-full: the git oracles again on ten times as many trees and edits,
# from a seed never recorded (the current hour unless ORACLE_SEED is given);
# date_format against the eight date libraries run now on fresh patterns and
# instants from the same seed (research/devfacts/datefmt/gen_live.py, then
# research/datefmt/record.sh; needs java + javac 21, node + npm 22, python3
# 3.13, ruby 3.3, php 8.3, gcc, curl, and network for the first ICU4J and
# date-fns download).

SHELL := /bin/bash
CARGO ?= cargo
ROOT := ../..
ORACLE_SEED ?= $(shell date +%Y%m%d%H)

.PHONY: verify verify-full hygiene tools test oracle-full datefmt-live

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
	$(CARGO) test -q --release -p devfacts -- --nocapture > $(LOG) 2>&1 || { tail -60 $(LOG); exit 1; }
	@grep -oE '(oracle|documented|protocol):.*' $(LOG)

verify-full: verify oracle-full datefmt-live

FULL_LOG := $(ROOT)/target/devfacts-oracle-full.log
oracle-full:
	DEVFACTS_ORACLE_SEED=$(ORACLE_SEED) DEVFACTS_ORACLE_REPOS=600 DEVFACTS_ORACLE_EDITS=2000 \
	  $(CARGO) test -q --release -p devfacts --test gitignore_oracle -- --nocapture > $(FULL_LOG) 2>&1 || { tail -60 $(FULL_LOG); exit 1; }
	@grep -oE 'oracle:.*' $(FULL_LOG)

LIVE := $(abspath $(ROOT)/target/devfacts-datefmt-live)
LIVE_LOG := $(ROOT)/target/devfacts-datefmt-live.log
datefmt-live:
	@for t in java javac node npm ruby php gcc curl; do command -v $$t >/dev/null || { echo "devfacts: datefmt-live needs $$t on PATH"; exit 1; }; done
	rm -rf $(LIVE) && mkdir -p $(LIVE)
	python3 -I $(ROOT)/research/devfacts/datefmt/gen_live.py --seed $(ORACLE_SEED) $(ROOT)/crates/datefmt/tests/data $(LIVE)
	$(ROOT)/research/datefmt/record.sh $(LIVE) > $(LIVE_LOG) 2>&1 || { tail -30 $(LIVE_LOG); exit 1; }
	DEVFACTS_DATEFMT_DATA=$(LIVE) $(CARGO) test -q --release -p devfacts --test date_format_corpus -- --nocapture >> $(LIVE_LOG) 2>&1 || { tail -60 $(LIVE_LOG); exit 1; }
	@grep -oE '(datefmt record|oracle):.*' $(LIVE_LOG)
