# tarsync gate. Run from the repository root as `make verify.tarsync`, or
# here as `make verify`.
#
# verify (quick, no network, no oracles; about 30 s on 4 vCPU from a cold
# build, under 10 s warm):
#   hygiene   no_std + alloc, forbid(unsafe_code), no `unsafe` anywhere in src/
#             (zero external dependencies is checked by the root Makefile)
#   wasm      the library builds for wasm32-unknown-unknown without std
#   test      cargo test --release: unit tests, the ambiguity corpus (every
#             rule rejected with its code), finding reproducers, the real
#             corpus (1,468 archives replayed from header-only skeletons), the
#             soundness replay (30,935 generated archives vs. the recorded
#             verdicts of six readers), model fidelity (the six executable
#             reader models in tests/models reproduce all 185,610 recorded
#             verdicts), the bounded model check (every archive of the
#             181,670-archive space B that tarsync accepts is read
#             identically by the six models), 1,000,000 mutated inputs
#             without a panic, linear time, streaming reader == slice verifier
#
# verify-full (needs go, node + npm, GNU tar 1.35, python 3.13, cargo with
# network on the first oracle build):
#   oracles   build the pinned reader builds (research/tarsync/oracles)
#   findings  every FINDINGS.md reproducer still splits the readers as recorded
#   record    re-run all six readers over the recorded 30,935 archives and
#             require byte-identical verdicts (detects oracle drift)
#   bounded   run the six real readers over every archive of the bounded
#             space B that tarsync accepts: each must list tarsync's members
#             and match its model (about 50 s)
#   model-fresh  MODEL_FRESH_N random archives (1,000,000 by default, about
#             25 s) checked against the six reader models: 0 counterexamples
#             (counterexamples are written to /tmp/tarsync-model-fresh for
#             the real readers)
#   fresh     FRESH_N random archives from seeds never recorded: 0 violations
#             (20,000 by default, about 30 s; the readers run at ~750 archives/s)
#
# refetch (network, not part of any gate): re-download REFETCH_K real archives
# per source, check sha256, verdicts and skeletons against the committed corpus.

SHELL := /bin/bash
CARGO ?= cargo
PY ?= python3
ROOT := ../..
R := $(ROOT)/research/tarsync
FRESH_SEED ?= 1000000
FRESH_N ?= 20000
MODEL_FRESH_SEED ?= 10000000
MODEL_FRESH_N ?= 1000000
REFETCH_K ?= 10

.PHONY: verify verify-full hygiene wasm test oracles findings record bounded model-fresh fresh refetch

verify: hygiene wasm test

hygiene:
	@grep -qx '#!\[no_std\]' src/lib.rs || { echo 'tarsync: src/lib.rs is not #![no_std]'; exit 1; }
	@grep -qx '#!\[forbid(unsafe_code)\]' src/lib.rs || { echo 'tarsync: missing #![forbid(unsafe_code)]'; exit 1; }
	@! grep -rnw unsafe src --include=*.rs | grep -v '^src/lib.rs:.*no `unsafe`' || { echo 'tarsync: unsafe in src/'; exit 1; }
	@echo 'tarsync: no_std, forbid(unsafe_code), no unsafe blocks'

wasm:
	$(CARGO) build -q -p tarsync --lib --no-default-features --target wasm32-unknown-unknown
	@echo 'tarsync: wasm32-unknown-unknown no_std build ok'

LOG := $(ROOT)/target/tarsync-test.log
test:
	@mkdir -p $(ROOT)/target
	$(CARGO) test -q --release -p tarsync -- --nocapture > $(LOG) 2>&1 || { tail -60 $(LOG); exit 1; }
	@grep -oE '(ambiguity corpus|real corpus|soundness replay|model fidelity|bounded model check|random model check|robustness|linear time):.*' $(LOG)

verify-full: verify oracles findings record bounded model-fresh fresh

oracles:
	$(R)/oracles/build.sh

findings:
	$(PY) $(R)/findings/findings.py

record:
	$(PY) $(R)/record.py --x --r 20000 --write /tmp/tarsync-record.tsv > /tmp/tarsync-record.log || { tail -20 /tmp/tarsync-record.log; exit 1; }
	@grep -v '^#' /tmp/tarsync-record.tsv | cmp -s - <(grep -v '^#' tests/data/oracle-record.tsv) \
	  || { echo 'tarsync: reader verdicts differ from tests/data/oracle-record.tsv (oracle drift?)'; exit 1; }
	@echo 'tarsync: recorded reader verdicts reproduce byte for byte'

bounded:
	$(PY) $(R)/bounded.py

model-fresh:
	$(CARGO) build -q --release -p tarsync --example bounded
	$(ROOT)/target/release/examples/bounded random $(MODEL_FRESH_SEED) $(MODEL_FRESH_N) /tmp/tarsync-model-fresh

fresh:
	set -o pipefail; $(PY) $(R)/record.py --r $(FRESH_N) --r-start $(FRESH_SEED) | tee /tmp/tarsync-fresh.log | grep -E '^(archives|accepted|SOUNDNESS)'

refetch:
	$(PY) $(R)/corpus/refetch.py --per-source $(REFETCH_K)
