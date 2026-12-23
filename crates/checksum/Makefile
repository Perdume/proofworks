# checksum gate. Run from the repository root as `make verify.checksum`, or here
# as `make verify`.
#
# verify (quick, no network; a few seconds):
#   hygiene   no_std, forbid(unsafe_code), no `unsafe` in src/
#   wasm      the library builds for wasm32-unknown-unknown without std
#   test      cargo test --release:
#             - oracle: a differential against Go hash/crc32 (IEEE + Castagnoli),
#               hash/adler32 and hash/crc64 (ECMA, ISO, and the reflected
#               Rocksoft and Jones polynomials), over structured inputs, all
#               256 single bytes, random inputs, and seeded large inputs up to
#               1 MB across the Adler-32 NMAX boundary (research/round43).
#               crc32 and adler32 are also cross-checked against Python zlib.
#             - robustness: chunked updates always equal the one-shot result;
#               byte-by-byte over the NMAX boundary; empty updates are no-ops;
#               200k random texts never panic.
#             - documented: RevEng check values (CRC-64/NVME, /REDIS, /GO-ISO
#               too), empty values, all seven algorithms.
#             - hd: profiles of CRC-32 and CRC-32C equal Koopman's published
#               lists; shortest multiples equal plain enumeration on small CRCs.
#   hd        research/checksum-hd (OP-20, CRC-64 Hamming distances):
#             - every witness file divides by its generator, checked twice:
#               Python integers (verify_witnesses.py) and `checksum witness`;
#             - orders.py: the order of x (HD=3 lengths) with a prime
#               certificate for each polynomial;
#             - cross_check.py: the search programs against brute force, an
#               independent Python search, Koopman's published values and each
#               other (hdfast against hdsearch, and its --lo continuation);
#             - hdfast_brute.py: hdfast against plain enumeration on 12 small
#               CRCs (every minimum-degree multiple, both kernels);
#             - ecma_bch.py: the facts the ECMA-182 weight-6 proof uses;
#             - gen_known.py --check / table.py --check / gen_lean.py --check:
#               src/known.rs, the README table, RESULTS.md and the Lean table
#               rows (lean/Checksum/*.lean) follow from the witnesses and logs.
#
# verify-full also re-runs the shorter exact searches behind the CRC-64 table
# (research/checksum-hd/rerun.sh quick, a few minutes) and runs oracle-drift (scripts/oracle-drift.sh checksum): the pinned
# oracle re-derives the committed corpus in a scratch directory and any byte
# difference fails (exit 1); an oracle that cannot run here fails as
# UNVERIFIED (exit 2). Pins: scripts/oracle-pins.env and the lockfiles under
# research/; table in research/ORACLES.md.

SHELL := /bin/bash
CARGO ?= cargo
ROOT := ../..
RES := $(ROOT)/research/round43/checksum

HD := $(ROOT)/research/checksum-hd

.PHONY: verify verify-full hygiene wasm test hd hd-full oracle-drift

verify: hygiene wasm test hd

hygiene:
	@grep -qx '#!\[no_std\]' src/lib.rs || { echo 'checksum: src/lib.rs is not #![no_std]'; exit 1; }
	@grep -qx '#!\[forbid(unsafe_code)\]' src/lib.rs || { echo 'checksum: missing #![forbid(unsafe_code)]'; exit 1; }
	@! grep -rnw unsafe src --include=*.rs || { echo 'checksum: unsafe in src/'; exit 1; }
	@echo 'checksum: no_std, forbid(unsafe_code), no unsafe blocks'

wasm:
	$(CARGO) build -q -p checksum --lib --no-default-features --target wasm32-unknown-unknown
	@echo 'checksum: wasm32-unknown-unknown no_std build ok'

LOG := $(ROOT)/target/checksum-test.log
test:
	@mkdir -p $(ROOT)/target
	$(CARGO) test -q --release -p checksum -- --nocapture > $(LOG) 2>&1 || { tail -60 $(LOG); exit 1; }
	@grep -oE '(oracle|robustness|documented):.*' $(LOG)

hd:
	@python3 -I $(HD)/verify_witnesses.py > $(ROOT)/target/checksum-witness-py.log || { cat $(ROOT)/target/checksum-witness-py.log; exit 1; }
	@echo "hd: $$(tail -1 $(ROOT)/target/checksum-witness-py.log)"
	@$(CARGO) run -q --release -p checksum -- witness $(HD)/witnesses/*.txt > $(ROOT)/target/checksum-witness.log || { cat $(ROOT)/target/checksum-witness.log; exit 1; }
	@echo "hd: $$(grep -c ': ok' $(ROOT)/target/checksum-witness.log) witness files also check with \`checksum witness\` (Rust)"
	@python3 -I $(HD)/orders.py > $(ROOT)/target/checksum-orders.log || { cat $(ROOT)/target/checksum-orders.log; exit 1; }
	@echo "hd: orders of x certified for $$(grep -c '\[ok\]' $(ROOT)/target/checksum-orders.log) generators (HD=3 lengths)"
	@python3 -I $(HD)/ecma_bch.py > $(ROOT)/target/checksum-bch.log || { cat $(ROOT)/target/checksum-bch.log; exit 1; }
	@echo "hd: ECMA-182 weight-6 proof: $$(grep -c '^ok' $(ROOT)/target/checksum-bch.log) premises check"
	@python3 -I $(HD)/gen_known.py --check
	@python3 -I $(HD)/table.py --check
	@python3 -I $(HD)/gen_lean.py --check
	@python3 -I $(HD)/cross_check.py $$($(HD)/build.sh)/hdsearch
	@python3 -I $(HD)/hdfast_brute.py $$($(HD)/build.sh)/hdfast

hd-full:
	@$(HD)/rerun.sh quick

verify-full: verify hd-full oracle-drift

oracle-drift:
	@$(ROOT)/scripts/oracle-drift.sh checksum
