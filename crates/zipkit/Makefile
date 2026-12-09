# zipkit gate. Run from the repository root as `make verify.zipkit`, or here
# as `make verify`.
#
# verify (quick, no network; about 20 s warm on 4 vCPU):
#   hygiene   no_std + alloc, forbid(unsafe_code), no `unsafe` in src/
#   wasm      the library builds for wasm32-unknown-unknown without std
#   test      cargo test --release:
#             - inflate vs zlib on the committed 600-stream corpus (zlib's
#               verdict and output for every stream, a third of them mutated)
#             - deflate round trip: 10,000 inputs, levels 0-9
#             - 12 fixtures from Python zipfile, Info-ZIP, Java, Go and
#               hand-built macOS / Korean Windows / Unicode Path / SFX shapes
#             - CRC-32 equal to the workspace checksum crate
#             - 110,000 mutated deflate streams and 200,000 mutated archives
#               without a panic
#   oracle    with python3 (and Info-ZIP unzip when installed):
#             - all 10,000 deflate outputs decoded by zlib to the original
#             - a fresh 10,000-stream zlib corpus (random seed) through inflate
#             - every archive the tests wrote, read by Python zipfile and unzip
#
# verify-full (python3, unzip, java, go; about 40 s plus 4 GiB of disk):
#   zip64     a sparse 4.1 GiB archive (ZIP64 sizes and an offset past 4 GiB)
#             listed, renamed by the streaming CLI rewrite, read back by Python
#             zipfile with CRC and by unzip -t
#   fixtures  regenerate the fixtures from the live writers; the recorded
#             names, CRCs and sizes must not drift

SHELL := /bin/bash
CARGO ?= cargo
PY ?= python3
ROOT := ../..
R := $(ROOT)/research/zipkit
T := $(ROOT)/target/zipkit-gate

.PHONY: verify verify-full hygiene wasm test oracle zip64 fixtures

verify: hygiene wasm test oracle

hygiene:
	@grep -qx '#!\[no_std\]' src/lib.rs || { echo 'zipkit: src/lib.rs is not #![no_std]'; exit 1; }
	@grep -qx '#!\[forbid(unsafe_code)\]' src/lib.rs || { echo 'zipkit: missing #![forbid(unsafe_code)]'; exit 1; }
	@! grep -rnw unsafe src --include=*.rs || { echo 'zipkit: unsafe in src/'; exit 1; }
	@echo 'zipkit: no_std, forbid(unsafe_code), no unsafe blocks'

wasm:
	$(CARGO) build -q -p zipkit --lib --no-default-features --target wasm32-unknown-unknown
	@echo 'zipkit: wasm32-unknown-unknown no_std build ok'

test:
	@rm -rf $(T) && mkdir -p $(T)
	ZIPKIT_DUMP=$(abspath $(T))/deflate.bin ZIPKIT_ZIPDUMP=$(abspath $(T))/zips \
	  $(CARGO) test -q --release -p zipkit -- --nocapture > $(T)/test.log 2>&1 || { tail -60 $(T)/test.log; exit 1; }
	@grep -oE '(inflate vs zlib|inflate robustness|deflate round trip|fixtures|zip robustness|crc32): .*' $(T)/test.log

oracle:
	@if ! command -v $(PY) >/dev/null; then echo 'zipkit: python3 not found, live zlib/zipfile oracle skipped'; exit 0; fi; \
	set -e; \
	$(PY) $(R)/check_deflate.py $(T)/deflate.bin; \
	$(PY) $(R)/zlib_corpus.py $(T)/fresh.bin 10000 $$RANDOM; \
	ZIPKIT_ZLIB_CORPUS=$(abspath $(T))/fresh.bin $(CARGO) test -q --release -p zipkit --test inflate zlib_corpus -- --nocapture 2>&1 | grep -E '^inflate vs zlib'; \
	if command -v unzip >/dev/null; then $(PY) $(R)/check_zips.py $(T)/zips; else echo 'zipkit: unzip not found, Info-ZIP check skipped'; fi

verify-full: verify zip64 fixtures

zip64:
	$(CARGO) build -q --release -p zipkit
	$(PY) $(R)/zip64_big.py $(ROOT)/target/release/zipkit $(T)/big

fixtures:
	$(PY) $(R)/make_fixtures.py $(T)/fixtures > /dev/null
	@diff <(cut -f1,2,3,4,5,6,7 tests/data/fixtures/fixtures.tsv) <(cut -f1,2,3,4,5,6,7 $(T)/fixtures/fixtures.tsv) \
	  || { echo 'zipkit: live writers now produce different names, flags, CRCs or sizes (fixture drift)'; exit 1; }
	@echo 'zipkit: fixtures regenerated from Python zipfile, Info-ZIP, Java and Go match the recorded facts'
