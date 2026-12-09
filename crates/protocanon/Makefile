# protocanon gate. Run from the repository root as `make verify.protocanon`, or
# here as `make verify`.
#
# verify (quick, no network, no oracles; about 40 s on 4 vCPU from a cold
# build):
#   hygiene   no_std + alloc, forbid(unsafe_code), no `unsafe` anywhere in src/
#             (zero external dependencies is checked by the root Makefile)
#   wasm      the library builds for wasm32-unknown-unknown without std
#   test      cargo test --release:
#             - bijection: 1,000,000 random message values of every torture
#               type: decode(encode(v)) == v and encode(v) is canonical
#             - mutation: 1,000,000 mutated encodings: the one-pass rule
#               checker reports nothing exactly when decode succeeds and
#               encode(decode(x)) == x, a malformation exactly when decode
#               fails; canonicalize is idempotent and keeps the value
#             - exhaustive: every byte string up to 3 bytes (pc3.Tiny,
#               pc3.Small) and 2 bytes (every other type), same properties
#             - oracle record: every recorded input (3,701 grammar-based
#               edge cases and 9,000 generated inputs, minus those the parsers
#               split on, which stay private) gets a verdict consistent with
#               what the eleven pinned parsers read (canonical/non-canonical:
#               all accept and read protocanon's value; invalid: all reject)
#             - rules: every rule on a minimal input, with its verdict
#             - descriptor: descriptor.proto and the torture set parse, are
#               canonical FileDescriptorSets; 200,000 broken sets never panic
#             - robustness: no panic on 1,000,000 random byte strings;
#               canonicalize is idempotent on them
#
# verify-full (needs go, java, python3, node + npm, cargo, cmake + ninja + g++,
# network on the first oracle build):
#   oracles   build the pinned parsers (research/protocanon/oracles/build.sh)
#   record    re-run all eleven parsers over the recorded inputs and require a
#             byte-identical public record (detects oracle drift)
#   fresh     FRESH_N generated inputs from seeds never recorded: 0 soundness
#             violations

SHELL := /bin/bash
CARGO ?= cargo
PY ?= python3
ROOT := ../..
R := $(ROOT)/research/protocanon
FRESH_SEED ?= 900
FRESH_N ?= 4000

.PHONY: verify verify-full hygiene wasm test oracles ref record fresh

verify: hygiene wasm test

hygiene:
	@grep -qx '#!\[no_std\]' src/lib.rs || { echo 'protocanon: src/lib.rs is not #![no_std]'; exit 1; }
	@grep -qx '#!\[forbid(unsafe_code)\]' src/lib.rs || { echo 'protocanon: missing #![forbid(unsafe_code)]'; exit 1; }
	@! grep -rnE '\bunsafe[[:space:]]*(\{|fn\b|impl\b|trait\b|extern\b)' src --include=*.rs || { echo 'protocanon: unsafe in src/'; exit 1; }
	@echo 'protocanon: no_std, forbid(unsafe_code), no unsafe blocks'

wasm:
	$(CARGO) build -q -p protocanon --lib --no-default-features --target wasm32-unknown-unknown
	@echo 'protocanon: wasm32-unknown-unknown no_std build ok'

LOG := $(ROOT)/target/protocanon-test.log
test:
	@mkdir -p $(ROOT)/target
	$(CARGO) test -q --release -p protocanon -- --nocapture > $(LOG) 2>&1 || { tail -60 $(LOG); exit 1; }
	@grep -oE '(bijection|mutation|exhaustive|oracle record|rules|robustness|descriptor): .*' $(LOG)

verify-full: verify oracles record fresh

oracles:
	$(R)/oracles/build.sh

ref:
	$(CARGO) build -q --release -p protocanon --bins --examples

record: ref
	$(PY) $(R)/diff.py --targeted --gen 1 3000 0 --gen 2 6000 2 --record /tmp/protocanon-record.tsv > /tmp/protocanon-record.log || { tail -30 /tmp/protocanon-record.log; exit 1; }
	@cmp -s /tmp/protocanon-record.tsv tests/data/oracle-record.tsv \
	  || { diff /tmp/protocanon-record.tsv tests/data/oracle-record.tsv | head -20; echo 'protocanon: oracle record differs from tests/data/oracle-record.tsv (oracle drift?)'; exit 1; }
	@echo 'protocanon: recorded oracle outcomes reproduce byte for byte'

fresh: ref
	set -o pipefail; $(PY) $(R)/diff.py --gen $(FRESH_SEED) $(FRESH_N) 2 | tee /tmp/protocanon-fresh.log | grep -E '^(inputs|oracle categories|SOUNDNESS)'
