# jpegmeta gate. Run from the repository root as `make verify.jpegmeta`, or here
# as `make verify`.
#
# verify (quick, no network; about 25 s cold, 5 s warm on 4 vCPU):
#   hygiene   no_std + alloc, forbid(unsafe_code), no `unsafe` in src/
#   nostd     the library builds without std
#   wasm      the library builds for wasm32-unknown-unknown
#   test      cargo test --release:
#             - 20 recorded fixtures (Samsung- and iPhone-style EXIF with GPS,
#               thumbnail, maker note, MPF + secondary image, motion photo,
#               progressive, restart markers, fill bytes, split ICC, CMYK +
#               Adobe + IPTC; PNG eXIf / XMP / text / APNG / raw profile; WebP
#               lossy / lossless / animated; AVIF with EXIF; two phone-shaped
#               HEIC files and a header): inspect equals what Pillow read
#               (format, size, orientation, DPI, GPS, position, capture time,
#               camera; HEIC by construction); every prefix reads, and once
#               the EXIF is whole gives the same capture time and camera
#             - every strip mode on every fixture: image bytes identical
#               (JPEG SOS..EOI, PNG IDAT, WebP bitstream), no location left,
#               ICC kept byte for byte, output a fixed point; GPS zeroed in place;
#               MPF index rewritten for a kept secondary image
#             - set_dpi 300 read back (JFIF and EXIF agree, PNG pHYs)
#             - every truncated prefix of every fixture, 120,000 mutated files,
#               EXIF loops and lying lengths: no panic, invariants hold
#             - peak heap at most 2x the input + 1 MiB
#             - CLI subcommands and exit codes
#   oracle    with python3 + Pillow (and ImageMagick when installed):
#             - every output of the tests decoded to the original pixels by
#               Pillow and ImageMagick; EXIF / XMP / comments / GPS gone per mode;
#               `inspect --json` of each fixture agrees with Pillow
#             - 200 fresh random files (random seed) built, inspected, stripped
#               and given DPI by the CLI, then judged the same way
#
# verify-full (python3 + Pillow, ImageMagick optional; about 60 s):
#   fixtures  rebuild the fixtures with today's Pillow: the facts it reads must
#             equal the recorded ones, and the whole test suite and oracle run
#             again on the rebuilt files
#   fresh     3,000 fresh random files through the CLI and the oracle
#   fuzz      2,000,000 mutated files with a random seed

SHELL := /bin/bash
CARGO ?= cargo
PY ?= python3
ROOT := ../..
R := $(ROOT)/research/jpegmeta
T := $(ROOT)/target/jpegmeta-gate
BIN := $(ROOT)/target/release/jpegmeta

.PHONY: verify verify-full hygiene nostd wasm test oracle fixtures fresh fuzz

verify: hygiene nostd wasm test oracle

hygiene:
	@grep -qx '#!\[no_std\]' src/lib.rs || { echo 'jpegmeta: src/lib.rs is not #![no_std]'; exit 1; }
	@grep -qx '#!\[forbid(unsafe_code)\]' src/lib.rs || { echo 'jpegmeta: missing #![forbid(unsafe_code)]'; exit 1; }
	@if grep -rnw unsafe src --include=*.rs | grep -v 'forbid(unsafe_code)'; then echo 'jpegmeta: unsafe in src/'; exit 1; fi
	@echo 'jpegmeta: no_std, forbid(unsafe_code), no unsafe blocks'

nostd:
	$(CARGO) build -q -p jpegmeta --lib --no-default-features

wasm:
	$(CARGO) build -q -p jpegmeta --lib --no-default-features --target wasm32-unknown-unknown
	@echo 'jpegmeta: wasm32-unknown-unknown no_std build ok'

test:
	@rm -rf $(T) && mkdir -p $(T)
	JPEGMETA_DUMP=$(abspath $(T))/dump $(CARGO) test -q --release -p jpegmeta -- --nocapture > $(T)/test.log 2>&1 || { tail -60 $(T)/test.log; exit 1; }
	@grep -oE '(fixtures|robustness|cli): .*' $(T)/test.log

has_pillow = $(PY) -c 'import PIL' 2>/dev/null

oracle:
	@if ! $(has_pillow); then echo 'jpegmeta: python3 with Pillow not found, live decoder oracle skipped'; exit 0; fi; \
	set -e; \
	$(CARGO) build -q --release -p jpegmeta; \
	$(PY) $(R)/oracle.py tests/data/fixtures $(T)/dump $(BIN); \
	$(PY) $(R)/fresh.py $(T)/fresh 200 $$RANDOM $(BIN)

verify-full: verify fixtures fresh fuzz

fixtures:
	@$(has_pillow) || { echo 'jpegmeta: verify-full needs python3 with Pillow'; exit 1; }
	@rm -rf $(T)/regen $(T)/regen-dump
	$(PY) $(R)/make_fixtures.py $(T)/regen > /dev/null
	@diff <(cut -f1-16 tests/data/fixtures/facts.tsv) <(cut -f1-16 $(T)/regen/facts.tsv) \
	  || { echo 'jpegmeta: Pillow now reads the rebuilt fixtures differently (fixture drift)'; exit 1; }
	@echo 'jpegmeta: fixtures rebuilt by today'"'"'s Pillow give the recorded facts'
	set -o pipefail; JPEGMETA_FIXTURES=$(abspath $(T))/regen JPEGMETA_DUMP=$(abspath $(T))/regen-dump $(CARGO) test -q --release -p jpegmeta --test fixtures -- --nocapture 2>&1 | grep -oE 'fixtures: .*|FAILED|panicked.*'
	$(PY) $(R)/oracle.py $(T)/regen $(T)/regen-dump $(BIN)

fresh:
	$(CARGO) build -q --release -p jpegmeta
	$(PY) $(R)/fresh.py $(T)/fresh-full 3000 $$RANDOM $(BIN)

fuzz:
	set -o pipefail; JPEGMETA_FUZZ=2000000 JPEGMETA_SEED=$$RANDOM$$RANDOM $(CARGO) test -q --release -p jpegmeta --test robust mutated -- --nocapture 2>&1 | grep -oE 'robustness: .*|FAILED|panicked.*'
