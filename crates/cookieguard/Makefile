# cookieguard gate. Run from the repository root as `make verify.cookieguard`,
# or here as `make verify`.
#
# verify (quick, no network, no oracles):
#   hygiene      no_std + alloc, forbid(unsafe_code), no `unsafe` in src/
#                (zero external dependencies is checked by the root Makefile)
#   wasm         the library builds for wasm32-unknown-unknown without std
#   test         cargo test --release:
#                - wpt: RFC 6265bis jar on the 886 WPT cookie tests (static
#                  extraction, research/cookieguard/wpt); all pass but the one
#                  WPT bug that every browser also fails
#                - spec: the §3.1 and §4.1.3 examples
#                - models: the 10 Cookie-header parser models give byte-identical
#                  results to the real parsers on all 87,381 corpus headers
#                  (digests in tests/data/oracle-record.tsv)
#                - desync: every header that any stack reads differently (and
#                  every Go/Python split) has an audit finding; 40,000 random
#                  browser-like headers without findings are read identically by
#                  all 10 stacks; the FINDINGS.md reproducers
#                - inverse: audit() reads back every cookie-string of 200,000
#                  random RFC 6265bis jars exactly; prefix guarantee
#                - cli, unit tests, doc tests
#
# verify-full (needs network for the first oracle build, plus go, python3,
# node + npm, ruby + gem, java + javac, php):
#   oracles      build the pinned real parsers (research/cookieguard/oracles)
#   record       re-run the 10 real parsers on the corpus and require the
#                digests in tests/data/oracle-record.tsv (detects oracle drift)
#   findings     the FINDINGS.md reproducers through the real parsers; the
#                models agree on each
#   deep         586,430 more headers: the real parsers against the models,
#                and the desync soundness check on all of them
#   spec         660,708 Set-Cookie lines stressing OWS, control characters,
#                Max-Age and Expires boundaries and the length limits: the parser
#                against an independent literal reading of §5.6 and §5.1.1
#                (research/cookieguard/spec/reference.py)
# Output files are overwritten on every run.

SHELL := /bin/bash
CARGO ?= cargo
PY ?= python3
ROOT := ../..
R := $(ROOT)/research/cookieguard
ORACLES ?= /tmp/cookieguard-oracles
GATE := /tmp/cookieguard-gate
MODELS := go python django werkzeug node-cookie-0.7 node-cookie-2 rack tomcat php rust-cookie

.PHONY: verify verify-full hygiene wasm test oracles record findings deep spec

verify: hygiene wasm test

hygiene:
	@grep -qx '#!\[no_std\]' src/lib.rs || { echo 'cookieguard: src/lib.rs is not #![no_std]'; exit 1; }
	@grep -qx '#!\[forbid(unsafe_code)\]' src/lib.rs || { echo 'cookieguard: missing #![forbid(unsafe_code)]'; exit 1; }
	@! grep -rnw unsafe src --include=*.rs || { echo 'cookieguard: unsafe in src/'; exit 1; }
	@echo 'cookieguard: no_std, forbid(unsafe_code), no unsafe blocks'

wasm:
	$(CARGO) build -q -p cookieguard --lib --no-default-features --target wasm32-unknown-unknown
	@echo 'cookieguard: wasm32-unknown-unknown no_std build ok'

LOG := $(ROOT)/target/cookieguard-test.log
SUMMARY := (wpt:|models:|desync\[|inverse:|cli:)
test:
	@mkdir -p $(ROOT)/target
	$(CARGO) test -q --release -p cookieguard -- --nocapture > $(LOG) 2>&1 || { tail -60 $(LOG); exit 1; }
	@grep -oE '^[.i]*$(SUMMARY).*' $(LOG) | sed -E 's/^[.i]*$(SUMMARY)/\1/'
	@echo "cookieguard: $$(grep -oE '^test result: ok\. [0-9]+ passed' $(LOG) | awk '{s+=$$4} END {print s}') tests passed"

verify-full: verify spec oracles record findings deep

oracles:
	$(R)/oracles/build.sh $(ORACLES)

record:
	@mkdir -p $(GATE)/record/out
	$(CARGO) run -q --release -p cookieguard --example corpus -- $(GATE)/record/corpus.hex
	$(PY) -I $(R)/oracles/run.py --oracles $(ORACLES) --corpus $(GATE)/record/corpus.hex --out $(GATE)/record/out 2>/dev/null
	$(PY) -I $(R)/oracles/record.py digest $(GATE)/record/out > $(GATE)/record/record.tsv
	@cmp -s <(grep -v '^#' $(GATE)/record/record.tsv) <(grep -v '^#' tests/data/oracle-record.tsv) \
	  || { echo 'cookieguard: real parser results differ from tests/data/oracle-record.tsv (oracle drift?)'; exit 1; }
	@echo 'cookieguard: the 10 real parsers reproduce the recorded digests on all 87,381 corpus headers'

findings:
	@mkdir -p $(GATE)/findings/model
	$(PY) -I $(R)/findings/findings.py --oracles $(ORACLES) --out $(GATE)/findings 2>/dev/null > $(GATE)/findings/real.txt
	$(CARGO) run -q --release -p cookieguard --example models -- $(GATE)/findings/cases.hex $(GATE)/findings/model
	@for m in $(MODELS); do \
	  $(PY) -I $(R)/oracles/record.py diff $(GATE)/findings/$$m.jsonl $(GATE)/findings/model/$$m.jsonl $(GATE)/findings/cases.hex >/dev/null \
	    || { echo "cookieguard: model $$m differs from the real parser on a FINDINGS reproducer"; exit 1; }; done
	@echo "cookieguard: $$(wc -l < $(GATE)/findings/cases.hex) FINDINGS reproducers, models == real parsers (real output: $(GATE)/findings/real.txt)"

deep:
	@mkdir -p $(GATE)/deep/out $(GATE)/deep/model
	$(CARGO) run -q --release -p cookieguard --example corpus -- $(GATE)/deep/corpus.hex deep
	$(PY) -I $(R)/oracles/run.py --oracles $(ORACLES) --corpus $(GATE)/deep/corpus.hex --out $(GATE)/deep/out 2>/dev/null
	$(CARGO) run -q --release -p cookieguard --example models -- $(GATE)/deep/corpus.hex $(GATE)/deep/model
	@for m in $(MODELS); do \
	  echo -n "$$m: "; $(PY) -I $(R)/oracles/record.py diff $(GATE)/deep/out/$$m.jsonl $(GATE)/deep/model/$$m.jsonl $(GATE)/deep/corpus.hex \
	    || { echo "cookieguard: model $$m differs from the real parser on the deep corpus"; exit 1; }; done
	$(CARGO) test -q --release -p cookieguard --test desync -- --ignored --nocapture 2>&1 | grep -E '^\.*desync\[deep\]' | sed 's/^\.*//'

spec:
	@mkdir -p $(GATE)/spec
	$(CARGO) run -q --release -p cookieguard --example setcookie -- gen $(GATE)/spec/lines.hex
	$(CARGO) run -q --release -p cookieguard --example setcookie -- parse $(GATE)/spec/lines.hex > $(GATE)/spec/cookieguard.txt
	$(PY) -I $(R)/spec/reference.py $(GATE)/spec/lines.hex > $(GATE)/spec/reference.txt
	@cmp -s $(GATE)/spec/cookieguard.txt $(GATE)/spec/reference.txt \
	  || { echo 'cookieguard: Set-Cookie parsing differs from research/cookieguard/spec/reference.py'; exit 1; }
	@echo "cookieguard: $$(wc -l < $(GATE)/spec/lines.hex) Set-Cookie lines: parser == independent reading of §5.6 and §5.1.1 ($$(grep -c expires= $(GATE)/spec/reference.txt) with a valid Expires, $$(grep -c '^ignore' $(GATE)/spec/reference.txt) ignored)"
