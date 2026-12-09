# urlguard gate. Run from the repository root as `make verify.urlguard`, or
# here as `make verify`.
#
# verify (quick, no network, no oracles):
#   hygiene   no_std + alloc, forbid(unsafe_code), no `unsafe` anywhere in src/
#             (zero external dependencies is checked by the root Makefile)
#   wasm      the library builds for wasm32-unknown-unknown without std
#   test      cargo test --release:
#             conformance  WPT urltestdata 979/979 (every component), WPT IDNA
#                          2,762/2,762, UTS #46 IdnaTestV2 6,394/6,394
#             models       Go, Python, urllib3 and requests models == recorded
#                          go1.24.7 net/url, CPython 3.13.18 urllib, urllib3 2.8.0
#                          parse_url and requests 2.34.2 (host and port passed to
#                          getaddrinfo) on all 30,785 recorded inputs; urllib3 +
#                          idna 3.20 on 18,475 IDNA inputs; the numeric-host
#                          resolver model == glibc getaddrinfo; every
#                          WHATWG-vs-node-22 difference in a documented class
#             soundness    check() accepts nothing the parsers disagree on:
#                          every authority of <= 5 characters over 17 symbols
#                          (4.5 million URLs), 300,000 random URLs,
#                          and the recorded real parsers on accepted inputs
#             findings     FINDINGS.md reproducers, in models and in the record
#             robustness   1,000,000 hostile inputs without a panic, href
#                          re-parses to itself, 64 KiB inputs under 0.5 s
#
# verify-full (network for the pinned downloads; node 22, go 1.24.7 and
# CPython 3.13.18 on PATH, urllib3 2.8.0 + requests 2.34.2 + idna 3.20 in
# its user site):
#   generated  tables, conformance corpora and differential inputs regenerate
#              byte for byte from the pinned Unicode 18.0.0 / WPT files, and the
#              IDNA 2008 tables from idna 3.20 + CPython unicodedata
#   record     re-run node, go, python, urllib3 and requests over both records
#              and require byte-identical readings (detects oracle drift)
#   fresh      FRESH_N new random URLs (seed FRESH_SEED) through the real
#              parsers: models identical, check() sound, node classes explained
#   exhaustive authorities up to EXHAUSTIVE characters (default 6, 72 million
#              URLs) and 5,000,000 random URLs

SHELL := /bin/bash
CARGO ?= cargo
PY ?= python3
ROOT := ../..
R := $(ROOT)/research/urlguard
DL ?= /tmp/urlguard-dl
FRESH_SEED ?= 7
FRESH_N ?= 20000
EXHAUSTIVE ?= 6

.PHONY: verify verify-full hygiene wasm test generated record fresh exhaustive

verify: hygiene wasm test

hygiene:
	@grep -qx '#!\[no_std\]' src/lib.rs || { echo 'urlguard: src/lib.rs is not #![no_std]'; exit 1; }
	@grep -qx '#!\[forbid(unsafe_code)\]' src/lib.rs || { echo 'urlguard: missing #![forbid(unsafe_code)]'; exit 1; }
	@! grep -rnw unsafe src --include=*.rs | grep -v 'forbid(unsafe_code)' | grep -v '^src/lib.rs:.*no `unsafe`' || { echo 'urlguard: unsafe in src/'; exit 1; }
	@echo 'urlguard: no_std, forbid(unsafe_code), no unsafe blocks'

wasm:
	$(CARGO) build -q -p urlguard --lib --no-default-features --target wasm32-unknown-unknown
	@echo 'urlguard: wasm32-unknown-unknown no_std build ok'

LOG := $(ROOT)/target/urlguard-test.log
test:
	@mkdir -p $(ROOT)/target
	$(CARGO) test -q --release -p urlguard -- --nocapture > $(LOG) 2>&1 || { tail -60 $(LOG); exit 1; }
	@grep -oE '(wpt urltestdata|wpt idna|uts46 conformance|go model|python model|urllib3 model|requests model|urllib3\+idna model|resolver model|whatwg vs node 22|soundness [a-z ]+|findings|robustness|large inputs)( \([^)]*\))?:.*' $(LOG)

verify-full: verify generated record fresh exhaustive

generated:
	$(R)/check_generated.sh $(DL)

record:
	$(PY) $(R)/record.py tests/data/oracle-record.tsv /tmp/urlguard-record.tsv
	@cmp -s /tmp/urlguard-record.tsv tests/data/oracle-record.tsv \
	  || { echo 'urlguard: real parser readings differ from tests/data/oracle-record.tsv (oracle drift?)'; diff /tmp/urlguard-record.tsv tests/data/oracle-record.tsv | head -20; exit 1; }
	$(PY) $(R)/record_idna.py tests/data/pyclients-idna-record.tsv /tmp/urlguard-idna-record.tsv
	@cmp -s /tmp/urlguard-idna-record.tsv tests/data/pyclients-idna-record.tsv \
	  || { echo 'urlguard: real urllib3/requests readings differ from tests/data/pyclients-idna-record.tsv'; diff /tmp/urlguard-idna-record.tsv tests/data/pyclients-idna-record.tsv | head -20; exit 1; }
	@echo 'urlguard: recorded node/go/python/urllib3/requests readings reproduce byte for byte'

fresh:
	$(R)/fetch.sh $(DL) >/dev/null
	$(PY) $(R)/gen_inputs.py $(DL)/urltestdata.json $(DL)/urltestdata-javascript-only.json /tmp/urlguard-fresh-inputs.tsv $(FRESH_N) $(FRESH_SEED)
	$(PY) $(R)/record.py /tmp/urlguard-fresh-inputs.tsv /tmp/urlguard-fresh.tsv
	$(PY) -E -P $(R)/gen_idna_inputs.py . /tmp/urlguard-fresh-idna-inputs.tsv $(FRESH_N) $(FRESH_SEED)
	$(PY) $(R)/record_idna.py /tmp/urlguard-fresh-idna-inputs.tsv /tmp/urlguard-fresh-idna.tsv
	URLGUARD_RECORD=/tmp/urlguard-fresh.tsv URLGUARD_IDNA_RECORD=/tmp/urlguard-fresh-idna.tsv $(CARGO) test -q --release -p urlguard --test models --test soundness --test findings -- --nocapture 2>&1 \
	  | tee /tmp/urlguard-fresh.log | grep -oE '(go model|python model|urllib3 model|requests model|urllib3\+idna model|resolver model|whatwg vs node 22|soundness vs recorded|findings)( \([^)]*\))?:.*' ; \
	  grep -q 'test result: FAILED' /tmp/urlguard-fresh.log && { tail -40 /tmp/urlguard-fresh.log; exit 1; } || true

exhaustive:
	URLGUARD_EXHAUSTIVE=$(EXHAUSTIVE) URLGUARD_RANDOM=5000000 $(CARGO) test -q --release -p urlguard --test soundness -- --nocapture 2>&1 \
	  | tee /tmp/urlguard-exhaustive.log | grep -oE 'soundness [a-z ]+( \([^)]*\))?:.*' ; \
	  grep -q 'test result: FAILED' /tmp/urlguard-exhaustive.log && { tail -40 /tmp/urlguard-exhaustive.log; exit 1; } || true
