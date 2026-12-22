# vidshrink gate (product bundle: CLI, WebAssembly module, the apps/vidshrink page).
# Run from the repository root as `make verify.vidshrink`, or here as `make verify`.
#
# verify (quick, no network; needs python3 and node; about 30 s on 4 vCPU cold):
#   hygiene    deny(unsafe_code) in lib.rs; `unsafe` only in src/wasm.rs (the
#              exports and the host-file imports); bundle depends on workspace
#              crates only (checked by the root Makefile)
#   test       cargo test (the container engine itself is mp4kit, gated by
#              make verify.mp4kit): inspect on 7 committed clips (H.264 with
#              B-frames, rotation 90, QuickTime with uneven frame times, no
#              sound, HEVC, fragmented, edit list starting mid-GOP); the identity
#              mux (the original's own samples given back as encoder output)
#              keeps every shown frame's time, the rotation and the sound bytes,
#              and is a fixed point; B-frame order and a start delay; the plan's
#              budget, resolution steps, H.264 levels and verdicts; truncated,
#              short-read and mutated files without a panic; CLI and exit codes
#   wasm       crates/vidshrink builds for wasm32-unknown-unknown
#   dist       apps/vidshrink/build.py --check: both committed pages are what the
#              app sources build, the engine sources did not change since, the
#              pages fit 1.5 MB, and with the same rustc the embedded engine is
#              byte for byte this checkout's build
#   node       apps/vidshrink/tests/dist.test.js on the engine embedded in the
#              committed page and on the fresh wasm build, through engine.js's
#              read-on-miss path: inspect and plan equal the native CLI, the
#              identity mux equals the native one byte for byte and passes
#              `vidshrink check`, errors stay metadata
#   oracle     with ffmpeg / ffprobe on PATH (skipped otherwise): every identity
#              mux has ffprobe's shown video times and sound packets (MD5) of its
#              original, the rotation, and decodes without an error
#
# verify-full (needs ffmpeg, ffprobe and require('playwright') with Chromium; about 90 s):
#   e2e        apps/vidshrink/tests/e2e.js: phone-sized videos (1080p 30 s H.264 +
#              AAC, portrait with a rotation tag, uneven frame times, no sound,
#              made by research/vidshrink/make_fixtures.sh into
#              target/vidshrink-work) through both committed pages from disk;
#              every download judged by research/vidshrink/oracle.py (H.264, sound
#              packets byte for byte, length within one frame, every frame, the
#              rotation, the size limit, no decode error); HEVC refused with the
#              iPhone setting, goals already met and too small, sound removed,
#              cancel, the engine without a worker, the artifact viewer's
#              downloads capability, zero network requests, no console errors

SHELL := /bin/bash
CARGO ?= cargo
PY ?= python3
ROOT := ../..
APP := $(ROOT)/apps/vidshrink
R := $(ROOT)/research/vidshrink
T := $(ROOT)/target/vidshrink-gate
W := $(ROOT)/target/vidshrink-work
WASM := $(ROOT)/target/wasm32-unknown-unknown/release/vidshrink.wasm
BIN := $(ROOT)/target/debug/vidshrink

.PHONY: verify verify-full hygiene test wasm dist node oracle e2e

verify: hygiene test wasm dist node oracle

hygiene:
	@grep -qx '#!\[deny(unsafe_code)\]' src/lib.rs || { echo 'vidshrink: src/lib.rs lacks #![deny(unsafe_code)]'; exit 1; }
	@test "$$(grep -rlw unsafe src --include=*.rs)" = "src/wasm.rs" || { echo 'vidshrink: unsafe outside src/wasm.rs'; exit 1; }
	@echo 'vidshrink: deny(unsafe_code), unsafe only in the wasm exports and imports'

test:
	@mkdir -p $(T)/dump
	@find $(T)/dump -name 'identity-*.mp4' -delete
	@VIDSHRINK_DUMP=$(abspath $(T))/dump $(CARGO) test -q -p vidshrink -- --nocapture > $(T)/test.log 2>&1 || { tail -60 $(T)/test.log; exit 1; }
	@grep -oE '(ops|cli): [a-zA-Z0-9].*' $(T)/test.log
	@echo "vidshrink: cargo test ok ($$(grep -c '^test result: ok' $(T)/test.log) suites)"

wasm:
	$(CARGO) build -q --release -p vidshrink --lib --target wasm32-unknown-unknown
	@echo "vidshrink: wasm32 build ok ($$(wc -c < $(WASM)) bytes before stripping)"

dist: wasm
	@$(PY) -I $(APP)/build.py --check

node: wasm
	@$(CARGO) build -q -p vidshrink
	@node $(APP)/tests/dist.test.js --dump $(T)/dump --cli $(BIN)
	@node $(APP)/tests/dist.test.js --dump $(T)/dump --cli $(BIN) --wasm $(WASM)

# One command for `!`: written as `a && b`, `! $(has_ff)` negated only the first
# test, so without ffmpeg (the GitHub runner) the oracle ran anyway, died looking for
# ffprobe, and `| tail -1` hid that (pipefail now keeps the oracle's exit status).
has_ff = { command -v ffmpeg && command -v ffprobe; } >/dev/null

oracle:
	@if ! $(has_ff); then echo 'vidshrink: ffmpeg / ffprobe not found, live oracle skipped'; exit 0; fi; \
	set -o pipefail; $(PY) -I $(R)/oracle.py --identity $(T)/dump $(APP)/tests/fixtures | tail -1

verify-full: verify e2e

e2e:
	@$(has_ff) || { echo 'vidshrink: verify-full needs ffmpeg and ffprobe'; exit 1; }
	@node $(APP)/tests/e2e.js $(W)
