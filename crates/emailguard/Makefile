# emailguard gate. Run from the repository root as `make verify.emailguard`,
# or here as `make verify`.
#
# verify (quick, no network, no oracles):
#   hygiene      no_std + alloc, forbid(unsafe_code), no `unsafe` in src/
#                (zero external dependencies is checked by the root Makefile)
#   wasm         the library builds for wasm32-unknown-unknown without std
#   test         cargo test --release:
#                - models: the 12 parser and validator models give the same
#                  result as the real libraries on all 110,618 corpus strings
#                  (digests in tests/data/oracle-record.tsv)
#                - spec: the 12 RFC 5321 / RFC 5322 / HTML judgments agree with a
#                  literal set-semantics reading of the RFC ABNF on the same
#                  corpus (digests in tests/data/spec-record.tsv); RFC 5322
#                  Appendix A, RFC 5321 examples
#                - desync: every string that two models read as different
#                  mailboxes has a hazard; 40,000 plain addresses agree; the
#                  published CVE-2023-27043 and PortSwigger reproducers
#                - nesting: the two Python models give CPython's answers on
#                  comments and groups nested up to 100 deep
#                  (tests/data/nesting-record.tsv) and are "unmodeled" beyond;
#                  RFC 5322 comments nest to any depth; no input takes more
#                  stack than another (200,000 repetitions on 256 KiB)
#                - cli, unit tests (Punycode RFC 3492 samples, hazards, ...)
#
# verify-full (needs network for the first oracle build, plus go, python3,
# node + npm + Playwright's Chromium, php, ruby, java + javac):
#   oracles      build the pinned real libraries and fetch the RFC texts
#                (research/emailguard/oracles/build.sh)
#   record       re-run the 12 real libraries on the corpus and require the
#                digests in tests/data/oracle-record.tsv (detects oracle drift)
#   spec         re-extract research/emailguard/spec/grammar.abnf from the RFC
#                texts (must be identical), run the ABNF reference on the corpus,
#                require tests/data/spec-record.tsv and line-by-line equality with
#                emailguard's verdicts (about 4 minutes)
#   tables       regenerate src/tables.rs from PHP's PCRE2 and the JDK (must be
#                identical)
#   nesting      re-run CPython on the nested addresses and measure again where
#                it raises RecursionError (must equal tests/data/nesting-record.tsv)
# Output files are overwritten on every run.

SHELL := /bin/bash
CARGO ?= cargo
PY ?= python3
ROOT := ../..
R := $(ROOT)/research/emailguard
ORACLES ?= /tmp/emailguard-oracles
GATE := /tmp/emailguard-gate

.PHONY: verify verify-full hygiene wasm test oracles record spec tables nesting

verify: hygiene wasm test

hygiene:
	@grep -qx '#!\[no_std\]' src/lib.rs || { echo 'emailguard: src/lib.rs is not #![no_std]'; exit 1; }
	@grep -qx '#!\[forbid(unsafe_code)\]' src/lib.rs || { echo 'emailguard: missing #![forbid(unsafe_code)]'; exit 1; }
	@! grep -rnw unsafe src --include=*.rs || { echo 'emailguard: unsafe in src/'; exit 1; }
	@echo 'emailguard: no_std, forbid(unsafe_code), no unsafe blocks'

wasm:
	$(CARGO) build -q -p emailguard --lib --no-default-features --target wasm32-unknown-unknown
	@echo 'emailguard: wasm32-unknown-unknown no_std build ok'

LOG := $(ROOT)/target/emailguard-test.log
SUMMARY := (models:|spec:|desync\[|nesting:|cli:)
test:
	@mkdir -p $(ROOT)/target
	$(CARGO) test -q --release -p emailguard -- --nocapture > $(LOG) 2>&1 || { tail -60 $(LOG); exit 1; }
	@grep -oE '^[.i]*$(SUMMARY).*' $(LOG) | sed -E 's/^[.i]*$(SUMMARY)/\1/'
	@echo "emailguard: $$(grep -oE '^test result: ok\. [0-9]+ passed' $(LOG) | awk '{s+=$$4} END {print s}') tests passed"

verify-full: verify oracles record spec tables nesting

oracles:
	$(R)/oracles/build.sh $(ORACLES)

record:
	@mkdir -p $(GATE)/record/out
	$(CARGO) run -q --release -p emailguard --example corpus -- $(GATE)/record/corpus.hex
	$(PY) -I $(R)/oracles/run.py --oracles $(ORACLES) --corpus $(GATE)/record/corpus.hex --out $(GATE)/record/out 2>/dev/null
	$(PY) -I $(R)/oracles/record.py digest $(GATE)/record/out $(GATE)/record/corpus.hex $(ORACLES) > $(GATE)/record/record.tsv
	@cmp -s <(grep -v '^#' $(GATE)/record/record.tsv) <(grep -v '^#' tests/data/oracle-record.tsv) \
	  || { echo 'emailguard: real library results differ from tests/data/oracle-record.tsv (oracle drift?)'; exit 1; }
	@echo "emailguard: the 12 real libraries reproduce the recorded digests on all $$(wc -l < $(GATE)/record/corpus.hex) corpus strings"

spec:
	@mkdir -p $(GATE)/spec
	$(PY) -I $(R)/spec/extract.py $(ORACLES)/rfc > $(GATE)/spec/grammar.abnf
	@cmp -s $(GATE)/spec/grammar.abnf $(R)/spec/grammar.abnf \
	  || { echo 'emailguard: research/emailguard/spec/grammar.abnf differs from the RFC texts'; exit 1; }
	$(CARGO) run -q --release -p emailguard --example corpus -- $(GATE)/spec/corpus.hex
	$(PY) -I $(R)/spec/check.py $(R)/spec/grammar.abnf $(GATE)/spec/corpus.hex > $(GATE)/spec/reference.txt
	$(CARGO) run -q --release -p emailguard --example spec -- $(GATE)/spec/corpus.hex > $(GATE)/spec/emailguard.txt
	@cmp -s $(GATE)/spec/reference.txt $(GATE)/spec/emailguard.txt \
	  || { echo 'emailguard: verdicts differ from the ABNF reference (see $(GATE)/spec)'; exit 1; }
	$(PY) -I $(R)/oracles/record.py spec $(GATE)/spec/reference.txt > $(GATE)/spec/record.tsv
	@cmp -s <(grep -v '^#' $(GATE)/spec/record.tsv) <(grep -v '^#' tests/data/spec-record.tsv) \
	  || { echo 'emailguard: ABNF reference results differ from tests/data/spec-record.tsv'; exit 1; }
	@echo "emailguard: grammar.abnf == the RFC texts; 12 judgments x $$(wc -l < $(GATE)/spec/corpus.hex) strings: emailguard == the ABNF reference"

tables:
	@mkdir -p $(GATE)/tables
	cd $(R)/tables && php -n -d pcre.jit=1 pcre_props.php > $(GATE)/tables/pcre_props.txt && java JavaProps.java > $(GATE)/tables/java_props.txt
	@cmp -s $(GATE)/tables/pcre_props.txt $(R)/tables/pcre_props.txt || { echo 'emailguard: PCRE2 character sets changed'; exit 1; }
	@cmp -s $(GATE)/tables/java_props.txt $(R)/tables/java_props.txt || { echo 'emailguard: JDK character sets changed'; exit 1; }
	$(PY) -I $(R)/tables/gen_tables.py > $(GATE)/tables/tables.rs
	@cmp -s $(GATE)/tables/tables.rs src/tables.rs || { echo 'emailguard: src/tables.rs is stale (gen_tables.py)'; exit 1; }
	@echo 'emailguard: src/tables.rs == PHP PCRE2 and JDK character sets'

nesting:
	@mkdir -p $(GATE)/nesting
	$(ORACLES)/venv/bin/python -I $(R)/oracles/nesting.py > $(GATE)/nesting/record.tsv
	@cmp -s <(grep -v '^#' $(GATE)/nesting/record.tsv) <(grep -v '^#' tests/data/nesting-record.tsv) \
	  || { echo 'emailguard: CPython on nested comments and groups differs from tests/data/nesting-record.tsv'; exit 1; }
	@echo "emailguard: CPython reproduces the $$(grep -c '^answer' tests/data/nesting-record.tsv) recorded answers on nested comments and groups, and raises RecursionError where recorded"
