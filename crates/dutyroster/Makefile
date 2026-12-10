# dutyroster gate (product bundle: rostermodel + satkit + ooxml + zipkit). Run from the
# repository root as `make verify.dutyroster`, or here as `make verify`.
#
# verify (quick, no network, no browser):
#   hygiene  unsafe code only in src/wasm.rs (the WASM exports); the bundle's
#            zero-external-dependency rule is checked by the root Makefile
#   test     cargo test --release:
#            - brute: 6,000 random small models (1-3 people, 2-5 days, 1-2 shifts, every rule
#              kind at random on/off, hard/soft, weights, previous-month days, requests, fixed
#              cells): the MaxSAT optimum of rostermodel's encoding of the page's settings =
#              the least cost of the product's own checker (tests/oracle) over every roster,
#              strict and with hard rules relaxed; rostermodel's checker = the oracle roster
#              by roster; the decoded roster costs exactly that; JSON round trip
#            - brute, rule by rule: 3,000 larger random models x 21 rosters: units per page
#              rule identical in rostermodel's report and the oracle's
#            - wards: three fixture wards (tests/data, research/dutyroster/make_fixtures.py):
#              enough (20 nurses) and tight (16) keep every hard rule with no shortfall; short
#              (12, 68 shifts over capacity) still gets a roster with the shortfall listed;
#              fixed cells survive solving again; contradicting hard rules give the roster
#              that breaks one unit and name it; a fixed cell on a shift the person cannot work
#              is refused; hand edits are re-checked; the .xlsx reads back cell for cell;
#              3,000 mutated settings files never panic
#   app      apps/dutyroster/dist is fresh (rebuilt from src/ around its WASM) and under
#            1.5 MB; the WASM inside dist/dutyroster.html, run in Node, gives the CLI's
#            roster, check report and .xlsx bytes on every ward (deterministic poll budget),
#            answers bad input with {"error"}, and a 2 s time limit ends on time
#
# verify-full (needs Playwright + Chromium): verify, rebuild the WASM and dist, then
#   e2e      both editions in Chromium from file://: example ward, pasted request table,
#            stop a long search (best roster kept), solve, edit a cell (re-checked = CLI
#            check, fixed), solve again around it, .xlsx = CLI bytes, settings file round
#            trip, save/load in this browser, next month; 0 network requests, 0 console errors
#   timing   each ward solved natively with 5 s and 20 s limits (the README table)

SHELL := /bin/bash
CARGO ?= cargo
PY ?= python3
NODE ?= node
ROOT := ../..
APP := $(ROOT)/apps/dutyroster
BIN := $(ROOT)/target/release/dutyroster
LOG := $(ROOT)/target/dutyroster-test.log

.PHONY: verify verify-full hygiene test app dist e2e timing

verify: hygiene test app

hygiene:
	@grep -qx '#!\[deny(unsafe_code)\]' src/lib.rs || { echo 'dutyroster: src/lib.rs lacks #![deny(unsafe_code)]'; exit 1; }
	@! grep -rln 'allow(unsafe_code)' src --include=*.rs | grep -vx 'src/wasm.rs' || { echo 'dutyroster: unsafe allowed outside src/wasm.rs'; exit 1; }
	@echo 'dutyroster: unsafe code only in src/wasm.rs (WASM exports)'

test:
	@mkdir -p $(ROOT)/target
	$(CARGO) test -q --release -p dutyroster > $(LOG) 2>&1 || { tail -60 $(LOG); exit 1; }
	@grep -E '^test result' $(LOG) | awk '{p+=$$4; f+=$$6} END {print "dutyroster: " p " tests passed, " f " failed"}'

app:
	$(CARGO) build -q --release -p dutyroster
	$(PY) $(APP)/build.py --check
	@if command -v $(NODE) >/dev/null; then $(NODE) $(APP)/tests/node_wasm.mjs $(APP)/dist $(BIN) tests/data; else echo 'dutyroster: node missing, app engine check skipped'; fi

verify-full: verify dist e2e timing

dist:
	$(PY) $(APP)/build.py
	@git -C $(ROOT) diff --quiet -- apps/dutyroster/dist || echo 'dutyroster: note: rebuilding the WASM here changed dist/ (toolchain difference); the committed dist still passed `app`'

e2e:
	$(NODE) $(APP)/tests/e2e.mjs $(APP)/dist $(BIN)

timing:
	@for w in enough tight short; do for s in 5 20; do \
	  $(BIN) solve tests/data/ward-$$w.json --seconds $$s --json 2>/dev/null | $(PY) -c "import json,sys; j=json.load(sys.stdin); r=j['result']; print('dutyroster timing: ward-$$w $$s s limit: %s, cost %s, hard %d, short %d, %.1f s' % (j['status'], j['cost'], r['hard_units'], sum(v['how_much'] for v in r['violations'] if v['rule']=='cover_min'), j['elapsed_ms']/1000))"; \
	done; done
