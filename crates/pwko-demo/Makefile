# pwko-demo gate (bundle: the WebAssembly module of the apps/pwko page, and the
# page). Run from the repository root as `make verify.pwko-demo`, or here as
# `make verify`. The engine itself is gated by crates/pwko (`make verify.pwko`).
#
# verify (quick, no network; needs python3 and node; about 30 s on 4 vCPU cold):
#   hygiene    deny(unsafe_code) in lib.rs; `unsafe` only in src/wasm.rs (the
#              exported functions); bundle depends on workspace crates only
#              (checked by the root Makefile)
#   test       cargo test: `check` gives exactly the findings and report of
#              `pwko check --json` for the 40 reviewed passwords, decode,
#              encode, rules, about, bad input and options as error metadata,
#              the result frame; apps/pwko/tests/golden.json (59 requests) is
#              what the engine gives today
#   wasm       crates/pwko-demo builds for wasm32-unknown-unknown
#   dist       apps/pwko/build.py --check: both committed pages are what the
#              app sources build, the engine sources and word lists did not
#              change since, the pages fit 1.5 MB, and with the same rustc the
#              embedded engine is byte for byte this checkout's build
#   node       apps/pwko/tests/dist.test.js on the engine embedded in the
#              committed pages and on the fresh wasm build: every golden
#              request gives the native metadata; 3,000 random passwords keep
#              the invariants with flat memory; the slowest crafted password and
#              a 1 MB one under 100 ms; the pages differ only by the CSP and
#              carry no network or storage code
#
# verify-full (needs require('playwright') with Chromium):
#   e2e        apps/pwko/tests/e2e.js: both pages from file:// in Chromium:
#              typing, masking and 보이기, the bar and the zxcvbn switch,
#              examples, the converter; no network request, no console error

SHELL := /bin/bash
CARGO ?= cargo
ROOT := ../..
APP := $(ROOT)/apps/pwko
WASM := $(ROOT)/target/wasm32-unknown-unknown/release/pwko_demo.wasm
LOG := $(ROOT)/target/pwko-demo-test.log

.PHONY: verify verify-full hygiene test wasm dist node e2e golden

verify: hygiene test wasm dist node

hygiene:
	@grep -qx '#!\[deny(unsafe_code)\]' src/lib.rs || { echo 'pwko-demo: src/lib.rs lacks #![deny(unsafe_code)]'; exit 1; }
	@test "$$(grep -rlw unsafe src --include=*.rs)" = "src/wasm.rs" || { echo 'pwko-demo: unsafe outside src/wasm.rs'; exit 1; }
	@echo 'pwko-demo: deny(unsafe_code), unsafe only in the wasm exports'

test:
	@mkdir -p $(ROOT)/target
	@$(CARGO) test -q -p pwko-demo -- --nocapture > $(LOG) 2>&1 || { tail -60 $(LOG); exit 1; }
	@grep -oE 'gate: .*' $(LOG) | sed 's/^/pwko-demo: /'
	@grep -E '^test result' $(LOG) | awk '{p+=$$4; f+=$$6} END {print "pwko-demo: " p " tests passed, " f " failed"}'

wasm:
	$(CARGO) build -q --release -p pwko-demo --lib --target wasm32-unknown-unknown
	@echo "pwko-demo: wasm32 build ok ($$(wc -c < $(WASM)) bytes before stripping)"

dist: wasm
	@python3 -I $(APP)/build.py --check

node: wasm
	@node $(APP)/tests/dist.test.js
	@node $(APP)/tests/dist.test.js --wasm $(WASM)

verify-full: verify e2e

e2e:
	@node $(APP)/tests/e2e.js

# Rewrites apps/pwko/tests/golden.json from the engine (after a reviewed change).
golden:
	PWKO_GOLDEN_WRITE=1 $(CARGO) test -q -p pwko-demo --test ops golden
