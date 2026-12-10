# dockerguard gate. Run from the repository root as `make verify.dockerguard`,
# or here as `make verify`.
#
# verify (offline, no Go; about 30 s cold on 4 vCPU, a few seconds warm):
#   hygiene   no_std + alloc, forbid(unsafe_code), no `unsafe` anywhere in src/
#             (zero external dependencies is checked by the root Makefile)
#   wasm      the library builds for wasm32-unknown-unknown without std
#   test      cargo test --release:
#             - corpus: 746 documents (our edge cases, the round-5 probe
#               corpus, the CANDIDATES-5 bypass files, buildkit's parser
#               testfiles and the 544 Dockerfiles in buildkit's Go tests)
#               identical to buildkit's canonical dump (tests/data/corpus.oracle)
#             - generated: 40,300 documents in six families (heredoc 10k,
#               mixed 10k, mutate 10k, cont 5k, long 300, stages 5k) against
#               recorded buildkit hashes (tests/data/gen-*.fnv)
#             - effective USER of every multi-stage file dockerfile2llb built
#               equals its image config User (tests/data/stages.users)
#             - lint: bypass regression, rule fixtures, verdicts vs `docker run`
#             - 300,000 generated/mutated inputs without a panic, linear time
#               (also 1 MiB against 2 MiB on FROM-only files, one-line
#               heredocs and 250-deep ${...}), 100k-deep nesting on a 512 KiB
#               stack
#
# verify-full (needs go and network; python3 for realworld and checkov):
#   oracles   build the buildkit v0.35.1 oracle (research/dockerguard/oracle)
#   drift     re-record every label with the live oracle; must equal tests/data
#   fresh     FRESH_N new documents per family from unrecorded seeds: 0
#             mismatches, and the effective USER of FRESH_N new stage files
#   realworld REALWORLD_K Dockerfiles per Docker Official Image at pinned
#             commits (research/dockerguard/realworld/sources.tsv, all 1,078
#             with K=0): parse and effective USER identical to buildkit
#   checkov   Checkov 3.4.14 on corpus/bypass: its root-user check passes the
#             custom-delimiter and <<- files (the CANDIDATES-5 bypass) while
#             dockerguard reports DG201 on all three
#
# runtime (needs a Docker daemon; not part of any gate): build and run
#   research/dockerguard/runtime/cases and print the uid next to DG201.

SHELL := /bin/bash
CARGO ?= cargo
PY ?= python3
ROOT := ../..
R := $(ROOT)/research/dockerguard
ORACLE := $(R)/oracle/bin/oracle
DIFF := $(ROOT)/target/release/examples/difftool
FRESH_SEED ?= 2000000
FRESH_N ?= 20000
REALWORLD_K ?= 0
CHECKOV ?= checkov
CHECKOV_VENV ?= /tmp/dockerguard-checkov

.PHONY: verify verify-full hygiene wasm test oracles tools drift fresh realworld checkov runtime

verify: hygiene wasm test

hygiene:
	@grep -qx '#!\[no_std\]' src/lib.rs || { echo 'dockerguard: src/lib.rs is not #![no_std]'; exit 1; }
	@grep -qx '#!\[forbid(unsafe_code)\]' src/lib.rs || { echo 'dockerguard: missing #![forbid(unsafe_code)]'; exit 1; }
	@! grep -rnw unsafe src --include=*.rs | grep -v 'forbid(unsafe_code)' || { echo 'dockerguard: unsafe in src/'; exit 1; }
	@echo 'dockerguard: no_std, forbid(unsafe_code), no unsafe blocks'

wasm:
	$(CARGO) build -q -p dockerguard --lib --no-default-features --target wasm32-unknown-unknown
	@echo 'dockerguard: wasm32-unknown-unknown no_std build ok'

LOG := $(ROOT)/target/dockerguard-test.log
test:
	@mkdir -p $(ROOT)/target
	$(CARGO) test -q --release -p dockerguard -- --nocapture > $(LOG) 2>&1 || { tail -60 $(LOG); exit 1; }
	@grep -oE '(corpus|[a-z]+ fuzz|effective USER|bypass regression|rule fixtures|docker run|robustness|linear time|stack safety):.*' $(LOG)

verify-full: verify oracles drift fresh realworld checkov

oracles:
	$(R)/oracle/build.sh

tools:
	$(CARGO) build -q --release -p dockerguard --examples --bins

drift: tools
	@set -e; d=$$(mktemp -d /tmp/dockerguard-drift.XXXXXX); $(R)/record.sh $$d > /dev/null; \
	diff -rq $$d tests/data --exclude=runtime.tsv \
	  || { echo 'dockerguard: live buildkit labels differ from tests/data (oracle drift?)'; exit 1; }; \
	echo 'dockerguard: every recorded label reproduces with the live buildkit oracle'

fresh: tools
	@set -e; for kind in heredoc mixed mutate cont stages; do \
	  $(DIFF) gen $$kind $(FRESH_SEED) $(FRESH_N) /tmp/dockerguard-fresh.frames; \
	  $(ORACLE) -frames /tmp/dockerguard-fresh.frames > /tmp/dockerguard-fresh.go 2>/dev/null; \
	  printf 'fresh %-8s ' $$kind; $(DIFF) diff /tmp/dockerguard-fresh.frames /tmp/dockerguard-fresh.go 3; \
	done; \
	$(ORACLE) -image-frames /tmp/dockerguard-fresh.frames > /tmp/dockerguard-fresh.img 2>/dev/null; \
	printf 'fresh users    '; $(DIFF) users /tmp/dockerguard-fresh.frames /tmp/dockerguard-fresh.img 3

realworld: tools
	@set -e; f=$$($(PY) $(R)/realworld/fetch.py --out /tmp/dockerguard-realworld --k $(REALWORLD_K)); \
	$(ORACLE) -frames $$f > /tmp/dockerguard-realworld.go 2>/dev/null; \
	printf 'realworld parse '; $(DIFF) diff $$f /tmp/dockerguard-realworld.go 3; \
	$(ORACLE) -image-frames $$f > /tmp/dockerguard-realworld.img 2>/dev/null; \
	printf 'realworld users '; $(DIFF) users $$f /tmp/dockerguard-realworld.img 3

checkov: tools
	@set -e; ck=$$(command -v $(CHECKOV) || true); \
	if [ -z "$$ck" ] || ! $$ck --version 2>/dev/null | grep -qx '3.4.14'; then \
	  [ -x $(CHECKOV_VENV)/bin/checkov ] || { $(PY) -m venv $(CHECKOV_VENV) && $(CHECKOV_VENV)/bin/pip install -q checkov==3.4.14; }; \
	  ck=$(CHECKOV_VENV)/bin/checkov; \
	fi; \
	$(PY) $(R)/checkov/check.py "$$ck" $(ROOT)/target/release/dockerguard corpus/bypass

runtime: tools
	$(R)/runtime/run.sh
