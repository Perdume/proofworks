# patchguard gates (candidates/CANDIDATES-2.md §2.4). Run from the repository root as
# `make verify.patchguard`, or here as `make verify`.
#
# verify (quick, no network, no oracles; ~30 s on 4 vCPU from a cold build):
#   hygiene   no_std + alloc, forbid(unsafe_code), no `unsafe` in src/
#             (zero external dependencies is checked by the root Makefile)
#   wasm      the library builds for wasm32-unknown-unknown without std
#   test      cargo test --release:
#             - drift bench: 2,300 cases x 3 patch kinds against the recorded
#               results of 7 applier configurations (bench/oracle-record.tsv);
#               0 silent misapplies on patchguard patches, the git model equals
#               git apply on all 6,900 runs, refinement (patchguard applied =>
#               git applied the same bytes), probe family correct >= git,
#               bench/BENCH.md up to date
#             - theorems: exhaustive small model (all files of <= 6 lines over
#               {a,b,c}, every single-line edit): validity, anchors, and 0
#               misapplies for insert-only drift, one cut-and-join, and
#               surviving anchors
#             - fuzz: 100,000 random edits (round trip, anchors, drift safety,
#               refinement) and 100,000 mutated patches without a panic
#             - cli: refusal, --check, --json, atomic multi-file, git
#               create/delete/rename, reanchor, path traversal
#
# verify-full (needs network once for research/patchguard/setup.sh; git 2.43,
# GNU patch 2.7.6, node, python3):
#   oracles   re-run all 7 applier configurations over the exported bench and
#             require the committed record byte for byte (detects oracle drift)
#   history   replay every commit of this repository: plain git diffs through
#             patchguard (refuse or exact), patchguard diffs through patchguard,
#             git apply, GNU patch -F0 and GNU patch (all exact), reanchor
#
# history-ext (network, not a gate): the same replay over 300 recent commits
# of six public repositories (README.md "Real repositories").

SHELL := /bin/bash
CARGO ?= cargo
PY ?= python3
ROOT := ../..
R := $(ROOT)/research/patchguard
BENCH_DIR ?= $(or $(TMPDIR),/tmp)/pgbench
LOG := $(ROOT)/target/patchguard-test.log

.PHONY: verify verify-full hygiene wasm test build oracles history history-ext

verify: hygiene wasm test
	@echo "patchguard: all quick gates passed"

hygiene:
	@grep -qx '#!\[no_std\]' src/lib.rs || { echo 'patchguard: src/lib.rs is not #![no_std]'; exit 1; }
	@grep -qx '#!\[forbid(unsafe_code)\]' src/lib.rs || { echo 'patchguard: missing #![forbid(unsafe_code)]'; exit 1; }
	@! grep -rnw unsafe src --include=*.rs | grep -v 'forbid(unsafe_code)' || { echo 'patchguard: unsafe in src/'; exit 1; }
	@echo 'patchguard: no_std, forbid(unsafe_code), no unsafe blocks'

wasm:
	$(CARGO) build -q -p patchguard --lib --no-default-features --target wasm32-unknown-unknown
	@echo 'patchguard: wasm32-unknown-unknown no_std build ok'

test:
	@mkdir -p $(ROOT)/target
	$(CARGO) test -q --release -p patchguard -- --nocapture > $(LOG) 2>&1 || { tail -60 $(LOG); exit 1; }
	@grep -oE '(drift bench|theorems T[0-9]|fuzz:|robustness:).*' $(LOG)
	@grep -E '^test result' $(LOG) | awk '{p+=$$4; f+=$$6} END {print "patchguard: " p " tests passed, " f " failed"}'

build:
	$(CARGO) build -q --release -p patchguard --bin patchguard --example bench

verify-full: verify build oracles history

oracles: build
	$(R)/setup.sh
	rm -rf $(BENCH_DIR)
	$(ROOT)/target/release/examples/bench export $(BENCH_DIR)
	$(PY) $(R)/oracles.py $(BENCH_DIR) --write $(BENCH_DIR)/record.tsv > $(BENCH_DIR)/summary.txt
	@cmp -s <(tail -n +2 $(BENCH_DIR)/record.tsv) <(tail -n +2 bench/oracle-record.tsv) \
	  || { echo 'patchguard: applier results differ from bench/oracle-record.tsv (oracle drift?)'; diff <(tail -n +2 $(BENCH_DIR)/record.tsv) <(tail -n +2 bench/oracle-record.tsv) | head; exit 1; }
	@echo 'patchguard: 7 applier configurations reproduce the recorded 6,900 x 7 results byte for byte'

history: build
	$(PY) $(R)/history.py --max-commits 100000 $(ROOT)

history-ext: build
	$(R)/clone_repos.sh
	$(PY) $(R)/history.py --max-commits 300 --json $(R)/history-ext.json $$(cat $(R)/repos.txt | sed 's|.*/|$(or $(TMPDIR),/tmp)/pg-repos/|')
