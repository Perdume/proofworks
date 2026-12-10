# dotenv-canon gate. Run from the repository root as `make verify.dotenv-canon`,
# or here as `make verify`.
#
# verify (quick, no network, no oracles; about 35 s on 4 vCPU from a cold build):
#   hygiene      no_std + alloc, forbid(unsafe_code), no `unsafe` in src/
#                (zero external dependencies is checked by the root Makefile)
#   wasm         the library builds for wasm32-unknown-unknown without std
#   test         cargo test --release:
#                - corpus: the six loader models reproduce the recorded behaviour of
#                  the real loaders on 91,364 generated files (digest per 256 files)
#                - grammar: LL(1) with no conflicts; the 20 character classes
#                  partition all 1,112,064 scalar values and match the parser; the
#                  hand-written parser == the table-driven LL(1) parser on every file
#                  of up to 4 tokens and on random sentences and near misses
#                - soundness: every accepted file (exhaustive values, line
#                  structures and inline comments, random sentences, the corpus) is
#                  read as exactly the parser's variables by all six models; every
#                  rule's example is rejected by that rule and splits the models
#                - format: quote() is sound and complete for every value with a
#                  spelling of up to 6 symbols; formatting keeps the variables and is
#                  idempotent
#                - conformance: conformance/ is up to date
#                - cli, robustness (no panic), linear time
#                - hostile input: 23 shapes x 200,000 repetitions (comment and blank runs,
#                  nested and unclosed ${...}, open quotes, words between lone carriage
#                  returns, ...) through every model, the parser and the formatter on a
#                  1 MiB stack, each in under 5 s; the two limits of the models: compose's
#                  interpolation depth (255 references modelled, 256 not, nor 255 around a
#                  megabyte) and what the references of a file fetch (1 MiB modelled to the
#                  byte, files that ask for gigabytes answered in under a second), each
#                  reported as a limit of the model
#
# verify-full (needs go, node v22 + npm, python 3, cargo, and network for the first
# oracle build):
#   oracles      build the pinned real loaders (research/dotenv-canon/oracles)
#   record       re-run the six real loaders on the 91,364 corpus files and require
#                the digests in tests/data/oracle-record.tsv (detects oracle drift)
#   conformance  the real loaders read every conformance case as recorded
#   canonical    the real loaders read CANON_N-ish canonical files (random sentences
#                and formatter outputs) as exactly the strict parser's variables
#   deep         the exhaustive tests one symbol deeper, 5x the random cases

SHELL := /bin/bash
CARGO ?= cargo
PY ?= python3
ROOT := ../..
R := $(ROOT)/research/dotenv-canon
GATE := /tmp/dotenv-canon-gate

.PHONY: verify verify-full hygiene wasm test oracles record conformance canonical deep

verify: hygiene wasm test

hygiene:
	@grep -qx '#!\[no_std\]' src/lib.rs || { echo 'dotenv-canon: src/lib.rs is not #![no_std]'; exit 1; }
	@grep -qx '#!\[forbid(unsafe_code)\]' src/lib.rs || { echo 'dotenv-canon: missing #![forbid(unsafe_code)]'; exit 1; }
	@! grep -rnw unsafe src --include=*.rs || { echo 'dotenv-canon: unsafe in src/'; exit 1; }
	@echo 'dotenv-canon: no_std, forbid(unsafe_code), no unsafe blocks'

wasm:
	$(CARGO) build -q -p dotenv-canon --lib --no-default-features --target wasm32-unknown-unknown
	@echo 'dotenv-canon: wasm32-unknown-unknown no_std build ok'

LOG := $(ROOT)/target/dotenv-canon-test.log
SUMMARY := (oracle record|grammar|classes|short files|random|robustness|linear time|hostile input|values|line structure|comments|corpus/|quote|spellings|format|conformance|[FLVC][0-9][0-9] )
test:
	@mkdir -p $(ROOT)/target
	$(CARGO) test -q --release -p dotenv-canon -- --nocapture --test-threads 4 > $(LOG) 2>&1 || { tail -60 $(LOG); exit 1; }
	@grep -oE '^\.*$(SUMMARY).*' $(LOG) | sed 's/^\.*//'

verify-full: verify oracles record conformance canonical deep

oracles:
	$(R)/oracles/build.sh

record:
	@rm -rf $(GATE)/corpus && mkdir -p $(GATE)
	$(CARGO) run -q --release -p dotenv-canon --example corpus -- $(GATE)/corpus
	$(PY) $(R)/record.py --corpus $(GATE)/corpus --write $(GATE)/record.tsv
	@grep -v '^#' $(GATE)/record.tsv | cmp -s - <(grep -v '^#' tests/data/oracle-record.tsv) \
	  || { echo 'dotenv-canon: real loader results differ from tests/data/oracle-record.tsv (oracle drift?)'; exit 1; }
	@echo 'dotenv-canon: the real loaders reproduce the recorded digests on all corpus files'

conformance:
	$(PY) $(R)/canonical.py conformance conformance/cases.jsonl

canonical:
	@rm -rf $(GATE)/canonical && mkdir -p $(GATE)
	$(CARGO) run -q --release -p dotenv-canon --example canonical -- $(GATE)/canonical
	$(PY) $(R)/canonical.py files $(GATE)/canonical

deep:
	DOTENV_CANON_DEPTH=1 $(CARGO) test -q --release -p dotenv-canon -- --nocapture > $(GATE)-deep.log 2>&1 || { tail -60 $(GATE)-deep.log; exit 1; }
	@grep -oE '^\.*$(SUMMARY).*' $(GATE)-deep.log | sed 's/^\.*//'
