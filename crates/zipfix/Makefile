# zipfix gate (product bundle: zipkit + hanenc). Run from the repository root
# as `make verify.zipfix`, or here as `make verify`.
#
# verify (quick, no network; about 40 s cold on 4 vCPU):
#   hygiene  unsafe code only in src/wasm.rs (the WASM exports); the bundle's
#            zero-external-dependency rule is checked by the root Makefile
#   test     cargo test --release: 10 fixtures in the shapes Korean users
#            receive + zipkit's 12 real-writer fixtures get their intended
#            names with every data byte kept (both targets); 300,000 random
#            Korean names read back from CP949 / NFC / NFD bytes without a flag;
#            100,000 mutated archives through fix without a panic
#   readers  every fixed archive read by Python zipfile and Info-ZIP unzip
#            (CP949 target through metadata_encoding / -O cp949), CRC and the
#            encrypted fixture's password checked; plus the before-fix baseline
#   app      apps/zipfix/dist is fresh (rebuilt from src/ around its WASM) and
#            under 1.5 MB; the WASM and glue inside dist/zipfix.html run in Node
#            and give byte-identical archives and identical reports to the CLI
#
# verify-full (needs Playwright + Chromium): rebuild the WASM and dist, then
#   e2e      both editions in Chromium from file://: drop a macOS archive,
#            download = CLI bytes, build an archive in the second tab, 0 network
#            requests, 0 console errors

SHELL := /bin/bash
CARGO ?= cargo
PY ?= python3
NODE ?= node
ROOT := ../..
R := $(ROOT)/research/zipfix
APP := $(ROOT)/apps/zipfix
T := $(ROOT)/target/zipfix-gate
BIN := $(ROOT)/target/release/zipfix

.PHONY: verify verify-full hygiene test readers app dist e2e

verify: hygiene test readers app

hygiene:
	@grep -qx '#!\[deny(unsafe_code)\]' src/lib.rs || { echo 'zipfix: src/lib.rs lacks #![deny(unsafe_code)]'; exit 1; }
	@! grep -rln 'allow(unsafe_code)' src --include=*.rs | grep -vx 'src/wasm.rs' || { echo 'zipfix: unsafe allowed outside src/wasm.rs'; exit 1; }
	@echo 'zipfix: unsafe code only in src/wasm.rs (WASM exports)'

test:
	@rm -rf $(T) && mkdir -p $(T)
	ZIPFIX_DUMP=$(abspath $(T))/fixed $(CARGO) test -q --release -p zipfix -- --nocapture > $(T)/test.log 2>&1 || { tail -60 $(T)/test.log; exit 1; }
	@grep -oE '(fixtures|detection|zipfix robustness): .*' $(T)/test.log

readers:
	@if ! command -v $(PY) >/dev/null || ! command -v unzip >/dev/null; then echo 'zipfix: python3 or unzip missing, reader check skipped'; exit 0; fi; \
	$(PY) $(R)/check_readers.py $(T)/fixed tests/data

app:
	$(CARGO) build -q --release -p zipfix
	$(PY) $(APP)/build.py --check
	@if command -v $(NODE) >/dev/null; then $(NODE) $(APP)/tests/node_wasm.mjs $(APP)/dist $(BIN) tests/data; else echo 'zipfix: node missing, app engine check skipped'; fi

verify-full: verify dist e2e

dist:
	$(PY) $(APP)/build.py
	@git -C $(ROOT) diff --quiet -- apps/zipfix/dist || echo 'zipfix: note: rebuilding the WASM here changed dist/ (toolchain difference); the committed dist still passed `app`'

e2e:
	$(NODE) $(APP)/tests/e2e.mjs $(APP)/dist $(BIN) tests/data
