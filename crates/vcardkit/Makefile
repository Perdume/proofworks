# vcardkit gate. Run from the repository root as `make verify.vcardkit`, or
# here as `make verify`.
#
# verify (quick, no network; about 30 s on 4 vCPU from a cold build):
#   hygiene   no_std + alloc, forbid(unsafe_code), no `unsafe` in src/
#             (zero external dependencies is checked by the root Makefile)
#   nostd     the library builds without std
#   wasm      the library builds for wasm32-unknown-unknown without std
#   test      cargo test --release:
#             - fold: every Hangul syllable (11,172) at every one of the 75
#               offsets a fold can fall on, 1- to 4-octet characters and every
#               Unicode scalar value, folded (3.0, 4.0) and as quoted-printable
#               (2.1): no physical line over 75 octets, no character cut,
#               unfold gives the line back, the reader sees no split; no soft
#               break leaves text such as END:VCARD at the start of a line
#             - roundtrip: 3,000 random files in vCard 2.1, 3.0 and 4.0
#               (Hangul, NFD jamo, emoji, every escape, CRLF in notes, 남궁 and
#               황보 names, numbers typed every which way) read back exactly;
#               the same input gives the same bytes; UIDs stay when contacts
#               are added
#             - fixtures: Apple, Google, Samsung (Android 2.1) and Outlook
#               exports and 12 broken files give exactly the reviewed findings
#               in tests/data/*/*.expected (every check shown, huge-photo by a
#               generated 1.5 MB photo); UTF-16 files are read; legacy
#               charsets go to the caller's decoder, also CP949 that is
#               valid UTF-8
#             - oracle: vcardkit reads the committed corpus (the exports, 24
#               files Python wrote, 24 vcardkit wrote; 119 contacts) exactly as
#               vobject 0.9.12 read it (tests/data/oracle/python.tsv)
#             - robustness: 40,000 random and mutated inputs without a panic,
#               findings ordered and capped, JSON one balanced line; 4,000
#               files of any text written clean or refused by contact; linear
#               time on 16 MB inputs (contacts, UTF-16, shared numbers, one
#               long line, folds, soft line breaks, base64, nesting, unpaired
#               END, parameters)
#             - korean: numbers, names, spreadsheet headings and birthdays as
#               people write them
#             - table: a row into a contact and back out of the written card:
#               성 and 이름 in two columns, two columns of one kind, numbers
#               without their first 0, a bracket beside a number
#             - cli: check, show, make (TSV, CSV and UTF-16 tables), checks,
#               exit codes, JSON lines
#
# verify-full (needs python3 with venv and pip; network on the first run):
#   oracle    research/vcardkit/compare.sh: vobject (pinned in
#             research/vcardkit/requirements.txt) re-reads the committed
#             corpus byte for byte, and both readers agree on 300 fresh files
#             from each writer
#   deep      a million fuzz inputs and 30,000 round-trip files

SHELL := /bin/bash
CARGO ?= cargo
ROOT := ../..
R := $(ROOT)/research/vcardkit
LOG := $(ROOT)/target/vcardkit-test.log

.PHONY: verify verify-full hygiene nostd wasm test oracle deep fixtures

verify: hygiene nostd wasm test

hygiene:
	@grep -qx '#!\[no_std\]' src/lib.rs || { echo 'vcardkit: src/lib.rs is not #![no_std]'; exit 1; }
	@grep -qx '#!\[forbid(unsafe_code)\]' src/lib.rs || { echo 'vcardkit: missing #![forbid(unsafe_code)]'; exit 1; }
	@if grep -rnwE 'unsafe' src --include=*.rs | grep -v 'forbid(unsafe_code)'; then echo 'vcardkit: unsafe in src/'; exit 1; fi
	@echo 'vcardkit: no_std, forbid(unsafe_code), no unsafe blocks'

nostd:
	$(CARGO) build -q -p vcardkit --lib --no-default-features

wasm:
	$(CARGO) build -q -p vcardkit --lib --no-default-features --target wasm32-unknown-unknown
	@echo 'vcardkit: wasm32-unknown-unknown no_std build ok'

test:
	@mkdir -p $(ROOT)/target
	$(CARGO) test -q --release -p vcardkit -- --nocapture --test-threads 4 > $(LOG) 2>&1 || { tail -60 $(LOG); exit 1; }
	@grep -oE '(fold|roundtrip|fixtures|oracle|robustness|linear time|korean|table|cli): .*' $(LOG) | sed 's/^/vcardkit: /'
	@grep -E '^test result' $(LOG) | awk '{p+=$$4; f+=$$6} END {print "vcardkit: " p " tests passed, " f " failed"}'

verify-full: verify oracle deep

oracle:
	@command -v python3 >/dev/null || { echo 'vcardkit: python3 missing, oracle skipped'; exit 0; }
	@bash $(R)/compare.sh 300

deep:
	VCARDKIT_FUZZ=1000000 VCARDKIT_SEEDS=30000 $(CARGO) test -q --release -p vcardkit --test robustness --test roundtrip -- --nocapture 2>&1 | grep -E 'robustness:|roundtrip:|panicked' | sed 's/^/vcardkit: /'; test $${PIPESTATUS[0]} -eq 0

# Rewrites the committed fixture files (shows where they come from).
fixtures:
	python3 -I $(R)/make_fixtures.py tests/data
