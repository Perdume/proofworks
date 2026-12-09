# inkmask gate. Run from the repository root as `make verify.inkmask`, or here
# as `make verify`.
#
# verify (quick, no network; about 40 s cold, 25 s warm on 4 vCPU):
#   hygiene   no_std + alloc, forbid(unsafe_code), no `unsafe` in src/
#   nostd     the library builds without std
#   wasm      the library builds for wasm32-unknown-unknown
#   test      cargo test --release:
#             - gate: 300 synthetic scenes (round and square seals, a seal over
#               black printed text, blue and black pen signatures, blank paper;
#               paper tint and texture, lighting slope, shadow, colour cast,
#               sensor noise, JPEG round trip), default options and ink hints:
#               mean / lowest IoU of the ink mask per kind >= 0.98 / 0.95
#               (seals), 0.98 / 0.92 (seal over text), 0.96 / 0.88
#               (signatures); no ink on blank paper; stray ink <= 0.1 %
#             - robust: 4,000 random pictures with random options, extreme
#               shapes (1 x 1 .. 5000 x 2), mutated scenes: no panic, every
#               output invariant holds
#             - props: softness never moves the mask, recolor keeps alpha, a
#               higher cut or speck size only removes, paper colour and exposure
#               do not matter, transparent input is paper, a pick on an edge
#               pixel finds the stroke
#             - determinism: 192 outputs equal tests/data/digest.txt
#             - perf: 12 MP under 10 s and peak heap <= 1.8x the input (recorded)
#             - cli: formats, options, report, exit codes
#   wasmcheck with node: the wasm32 build gives the same bytes as the native
#             build on the 192 determinism cases (research/inkmask/wasmcheck)
#
# verify-full (python3 + numpy + Pillow, node; about 2 min):
#   gate      3,000 scenes with a random seed
#   pillow    600 scenes through Pillow's real JPEG codec and the CLI
#             (research/inkmask/pillow_check.py), same bars
#   fuzz      200,000 random pictures with a random seed
#   compare   the stamp app's stand-in engine on the same scenes (report only)

SHELL := /bin/bash
CARGO ?= cargo
PY ?= python3
ROOT := ../..
R := $(ROOT)/research/inkmask
T := $(abspath $(ROOT)/target/inkmask-gate)
BIN := $(ROOT)/target/release/inkmask
WASMCHECK := $(abspath $(ROOT)/target/inkmask-wasmcheck)

.PHONY: verify verify-full hygiene nostd wasm test wasmcheck gate-full pillow fuzz compare

verify: hygiene nostd wasm test wasmcheck

hygiene:
	@grep -qx '#!\[no_std\]' src/lib.rs || { echo 'inkmask: src/lib.rs is not #![no_std]'; exit 1; }
	@grep -qx '#!\[forbid(unsafe_code)\]' src/lib.rs || { echo 'inkmask: missing #![forbid(unsafe_code)]'; exit 1; }
	@if grep -rnw unsafe src --include=*.rs | grep -v 'forbid(unsafe_code)'; then echo 'inkmask: unsafe in src/'; exit 1; fi
	@echo 'inkmask: no_std, forbid(unsafe_code), no unsafe blocks'

nostd:
	$(CARGO) build -q -p inkmask --lib --no-default-features

wasm:
	$(CARGO) build -q -p inkmask --lib --no-default-features --target wasm32-unknown-unknown
	@echo 'inkmask: wasm32-unknown-unknown no_std build ok'

test:
	@rm -rf $(T) && mkdir -p $(T)
	INKMASK_WASM_DIR=$(T)/wasm $(CARGO) test -q --release -p inkmask -- --nocapture > $(T)/test.log 2>&1 || { tail -60 $(T)/test.log; exit 1; }
	@grep -oE '(gate\[[a-z]+\]|robustness|props|determinism|perf|cli): .*' $(T)/test.log

wasmcheck:
	@if ! command -v node >/dev/null; then echo 'inkmask: node not found, wasm byte check skipped'; exit 0; fi; \
	set -e; \
	test -f $(T)/wasm/cases.tsv || INKMASK_WASM_DIR=$(T)/wasm $(CARGO) test -q --release -p inkmask --test determinism wasm_cases > /dev/null; \
	CARGO_TARGET_DIR=$(WASMCHECK) $(CARGO) build -q --release --target wasm32-unknown-unknown --manifest-path $(R)/wasmcheck/Cargo.toml; \
	node $(R)/wasmcheck/run.mjs $(WASMCHECK)/wasm32-unknown-unknown/release/inkmask_wasmcheck.wasm $(T)/wasm

verify-full: verify gate-full pillow fuzz compare

gate-full:
	set -o pipefail; INKMASK_SCENES=500 INKMASK_SEED=$$RANDOM $(CARGO) test -q --release -p inkmask --test gate -- --nocapture 2>&1 | grep -oE 'gate\[[a-z]+\]: .*|FAILED|panicked.*|"[a-z-]+: mean.*'

has_pillow = $(PY) -c 'import PIL, numpy' 2>/dev/null

pillow:
	@$(has_pillow) || { echo 'inkmask: verify-full needs python3 with numpy and Pillow'; exit 1; }
	$(CARGO) build -q --release -p inkmask
	@rm -rf $(T)/pillow
	INKMASK_SCENES=100 INKMASK_SEED=$$RANDOM INKMASK_PILLOW_DIR=$(T)/pillow $(CARGO) test -q --release -p inkmask --test gate pillow_cases > /dev/null
	$(PY) -I $(R)/pillow_check.py $(T)/pillow $(BIN) $$RANDOM

fuzz:
	set -o pipefail; INKMASK_FUZZ=200000 INKMASK_SEED=$$RANDOM$$RANDOM $(CARGO) test -q --release -p inkmask --test robust random_pictures -- --nocapture 2>&1 | grep -oE 'robustness: .*|FAILED|panicked.*'

compare:
	set -o pipefail; INKMASK_SCENES=200 $(CARGO) test -q --release -p inkmask --test gate stand_in_comparison -- --ignored --nocapture 2>&1 | grep -oE 'compare: .*|FAILED|panicked.*'
