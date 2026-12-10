# secretscan gate. Run from the repository root as `make verify.secretscan`, or
# here as `make verify`.
#
# verify (quick, no network; about 35 s on 4 vCPU from a cold build):
#   hygiene    no_std + alloc, forbid(unsafe_code), no `unsafe` in src/
#              (zero external dependencies is checked by the root Makefile)
#   wasm       the library builds for wasm32-unknown-unknown without std
#   test       cargo test --release:
#              - recall: 100% of 31,000+ generated secrets in 44 formats, in log,
#                config, JSON, YAML, shell and multi-line contexts; checksum and
#                key-math formats must come out Valid
#              - false valid: 0 of 220,000 random look-alikes, one-character edits,
#                documented examples and placeholders come out Valid; one-edit
#                GitHub/npm tokens are recognized (and masked)
#              - false alarms: 50,000 ordinary log lines (hashes, UUIDs, base64
#                images, digests, code) at or below tests/data/fp-limits.tsv;
#                baseline against detect-secrets-style entropy rules
#              - roundtrip: restore(mask(x)) == x on 100,000 random documents in
#                all three modes, also after tokens are rewritten
#              - oracle: CRC-32/base62, CRC-24, Bech32, bignum, base64 and PyPI
#                macaroons agree with research/secretscan/oracle.py
#              - frames: every secret inside an Invalid finding (a key block that
#                does not parse, a name that starts like a token's prefix, a JWT
#                shape) is found as it is alone; examples under a name stay Invalid
#              - pairing: a key after a BEGIN line that is not its own (named in a
#                sentence, left from a cut-off copy) is found and hidden
#              - decorated, collected: a key in the lines of a diff, quoted mail,
#                a log with times or line numbers, or behind the name a log tool
#                gives each line, is checked as the key it is
#              - preview: the partial preview of a key block is one of 28 written
#                texts, nothing copied from the block
#              - robustness: 300,000 random texts without a panic, linear time on
#                adversarial input; throughput; cli
#
# verify-full (needs python3 with pymacaroons 0.13.0 and cryptography):
#   oracle-drift  re-derive tests/data/oracle.tsv and diff
#   keys          fresh RSA/DSA/EC/Ed25519/Ed448/X25519/X448 keys from OpenSSL in
#                 every container, valid and corrupted, through the CLI
#   deep          a million-document round trip

SHELL := /bin/bash
CARGO ?= cargo
ROOT := ../..
R := $(ROOT)/research/secretscan

.PHONY: verify verify-full hygiene wasm test oracle-drift keys deep

verify: hygiene wasm test

hygiene:
	@grep -qx '#!\[no_std\]' src/lib.rs || { echo 'secretscan: src/lib.rs is not #![no_std]'; exit 1; }
	@grep -qx '#!\[forbid(unsafe_code)\]' src/lib.rs || { echo 'secretscan: missing #![forbid(unsafe_code)]'; exit 1; }
	@! grep -rnw unsafe src --include=*.rs || { echo 'secretscan: unsafe in src/'; exit 1; }
	@echo 'secretscan: no_std, forbid(unsafe_code), no unsafe blocks'

wasm:
	$(CARGO) build -q -p secretscan --lib --no-default-features --target wasm32-unknown-unknown
	@echo 'secretscan: wasm32-unknown-unknown no_std build ok'

LOG := $(ROOT)/target/secretscan-test.log
test:
	@mkdir -p $(ROOT)/target
	$(CARGO) test -q --release -p secretscan -- --nocapture --test-threads 4 > $(LOG) 2>&1 || { tail -60 $(LOG); exit 1; }
	@grep -oE '(recall|false valid|one-edit|documented|false alarms by kind|baseline|roundtrip|oracle|frames|pairing|decorated|collected|preview|robustness|linear time|throughput|cli):.*' $(LOG)

verify-full: verify oracle-drift keys deep

oracle-drift:
	@python3 -I $(R)/oracle.py | diff -q - tests/data/oracle.tsv >/dev/null || { echo 'secretscan: oracle.tsv drifted from research/secretscan/oracle.py'; exit 1; }
	@echo 'secretscan: python oracle re-derived, no drift'

keys:
	$(CARGO) build -q --release -p secretscan --bin secretscan
	python3 -I $(R)/keys_oracle.py $(ROOT)/target/release/secretscan

deep:
	SECRETSCAN_DOCS=1000000 $(CARGO) test -q --release -p secretscan --test roundtrip -- --nocapture 2>&1 | grep -E 'roundtrip:|panicked'
