# mp4kit gate. Run from the repository root as `make verify.mp4kit`, or here
# as `make verify`.
#
# verify (quick, no network; about 30 s cold, 15 s warm on 4 vCPU):
#   hygiene   no_std + alloc, forbid(unsafe_code), no `unsafe` in src/
#   nostd     the library builds without std
#   wasm      the library builds for wasm32-unknown-unknown
#   test      cargo test (overflow checks on):
#             - 11 recorded fixtures (ffmpeg 6.1.1: H.264 with and without
#               B-frames + AAC, 90-degree rotation, trimmed and delayed edit
#               lists, fragmented, HEVC .mov, video only, avc3 + Opus, negative
#               composition offsets; Chromium MediaRecorder clip): every packet
#               equals the recorded ffprobe -show_packets row (pos, size, pts,
#               dts, key, discard); codec, level, size, rate, channels and
#               rotation equal ffprobe's stream facts
#             - faststart remux of each: ftyp moov mdat, same samples, bytes and
#               timeline, and a second remux is byte-identical
#             - one hour of tables (245,040 samples with B-frames), co64 past
#               4 GiB, a 5 GiB mdat with a 64-bit header (nothing materialised)
#             - every truncation (159,791 files), 40,000 mutated files, lying
#               counts and offsets into the index: no panic, peak heap at most
#               160 bytes per input byte + 1 MiB
#             - CLI subcommands and exit codes
#   oracle    with ffmpeg / ffprobe on PATH (skipped otherwise):
#             - live ffprobe on every fixture equals `mp4kit packets`
#             - every file the tests wrote: same ffprobe timeline as its
#               source, no ffmpeg decode error, moov first
#             - 60 fresh random edit-list variants (random seed): engine equals
#               ffprobe, every 4th remuxed and judged the same way
#             - one hour at 25 fps + 8 kHz AAC (118,126 packets, built once and
#               cached in target/mp4kit-work): engine equals ffprobe, remux keeps
#               the timeline, ffmpeg demuxes it cleanly
#
# verify-full (ffmpeg, ffprobe; node + Playwright for the recording; about 3 min):
#   fixtures  rebuild the fixtures with today's ffmpeg: ffprobe's tables and
#             facts must equal the recorded ones, and the fixture tests pass on
#             the rebuilt files
#   fuzz      1,000,000 mutated files with a random seed
#   oracle    1,000 random edit-list variants, the one-hour remux fully decoded,
#             a 4.4 GB sparse remux (co64) decoded, a fresh MediaRecorder clip

SHELL := /bin/bash
CARGO ?= cargo
PY ?= python3
ROOT := ../..
R := $(ROOT)/research/mp4kit
T := $(ROOT)/target/mp4kit-gate
W := $(ROOT)/target/mp4kit-work
BIN := $(ROOT)/target/release/mp4kit
FX := tests/data/fixtures

.PHONY: verify verify-full hygiene nostd wasm test oracle fixtures fuzz oracle-full

verify: hygiene nostd wasm test oracle

hygiene:
	@grep -qx '#!\[no_std\]' src/lib.rs || { echo 'mp4kit: src/lib.rs is not #![no_std]'; exit 1; }
	@grep -qx '#!\[forbid(unsafe_code)\]' src/lib.rs || { echo 'mp4kit: missing #![forbid(unsafe_code)]'; exit 1; }
	@if grep -rnw unsafe src --include=*.rs | grep -v 'forbid(unsafe_code)'; then echo 'mp4kit: unsafe in src/'; exit 1; fi
	@echo 'mp4kit: no_std, forbid(unsafe_code), no unsafe blocks'

nostd:
	$(CARGO) build -q -p mp4kit --lib --no-default-features

wasm:
	$(CARGO) build -q -p mp4kit --lib --no-default-features --target wasm32-unknown-unknown
	@echo 'mp4kit: wasm32-unknown-unknown no_std build ok'

test:
	@rm -rf $(T) && mkdir -p $(T)
	MP4KIT_DUMP=$(abspath $(T))/dump $(CARGO) test -q -p mp4kit -- --nocapture > $(T)/test.log 2>&1 || { tail -60 $(T)/test.log; exit 1; }
	@grep -oE '(fixtures|large|robustness|cli): .*' $(T)/test.log

# One command for `!` and `||`: written as `a && b`, `! $(has_ff)` negated only the
# first test, so without ffmpeg the oracle ran anyway and died looking for ffprobe.
has_ff = { command -v ffmpeg && command -v ffprobe; } >/dev/null

oracle:
	@if ! $(has_ff); then echo 'mp4kit: ffmpeg / ffprobe not found, live oracle skipped'; exit 0; fi; \
	set -e; \
	$(CARGO) build -q --release -p mp4kit; \
	$(PY) $(R)/oracle.py $(FX) $(T)/dump $(BIN) $(W) --variants 60 --seed $$RANDOM --long

verify-full: verify fixtures fuzz oracle-full

fixtures:
	@$(has_ff) || { echo 'mp4kit: verify-full needs ffmpeg and ffprobe'; exit 1; }
	@rm -rf $(T)/regen && $(R)/make_fixtures.sh $(T)/regen
	@for f in $(T)/regen/*.packets; do \
	  cmp -s $$f $(FX)/$$(basename $$f) || { echo "mp4kit: ffprobe reads the rebuilt $$(basename $$f .packets) differently (fixture drift)"; exit 1; }; \
	done
	@diff <(grep -v mediarecorder $(FX)/facts.tsv) $(T)/regen/facts.tsv \
	  || { echo 'mp4kit: ffprobe stream facts drifted'; exit 1; }
	@echo 'mp4kit: fixtures rebuilt by today'"'"'s ffmpeg give the recorded ffprobe tables and facts'
	MP4KIT_FIXTURES=$(abspath $(T))/regen $(CARGO) test -q -p mp4kit --test fixtures -- --nocapture 2>&1 | grep -oE 'fixtures: .*|FAILED|panicked.*'

fuzz:
	MP4KIT_FUZZ=1000000 MP4KIT_SEED=$$RANDOM$$RANDOM $(CARGO) test -q --release -p mp4kit --test robust mutated -- --nocapture 2>&1 | grep -oE 'robustness: .*|FAILED|panicked.*'

oracle-full:
	@$(has_ff) || { echo 'mp4kit: verify-full needs ffmpeg and ffprobe'; exit 1; }
	$(CARGO) build -q --release -p mp4kit
	@rec=; if command -v node >/dev/null && node -e "require('playwright')" 2>/dev/null; then rec=--record; else echo 'mp4kit: node + Playwright not found, fresh recording skipped'; fi; \
	$(PY) $(R)/oracle.py $(FX) $(T)/dump $(BIN) $(W) --variants 1000 --seed $$RANDOM --remux-every 10 --long --decode-long --big $$rec
