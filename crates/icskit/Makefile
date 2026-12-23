# icskit gate. Run from the repository root as `make verify.icskit`, or here
# as `make verify`.
#
# verify (quick, no network; about 25 s on 4 vCPU from a cold build):
#   hygiene   no_std + alloc, forbid(unsafe_code), no `unsafe` in src/
#             (zero external dependencies is checked by the root Makefile)
#   nostd     the library builds without std
#   wasm      the library builds for wasm32-unknown-unknown without std
#   test      cargo test --release:
#             - fold: every Hangul syllable (11,172) at every one of the 75
#               offsets a fold can fall on, 1- to 4-octet characters and every
#               Unicode scalar value: no physical line over 75 octets, no
#               character cut, unfold gives the line back, the reader sees no
#               split
#             - roundtrip: 3,000 random calendars (Hangul, NFD jamo, emoji,
#               every escape, CRLF in text, Seoul/UTC/floating clocks, all-day
#               spans, alarms, RRULEs) read back exactly with no finding; the
#               same input gives the same bytes; UIDs stay when events are added
#               and differ between calendars; no text given to the writer starts
#               a line of its own
#             - checks: single values and lines that break a rule of RFC 5545
#               are reported on their line, and what only looks like it is not
#             - fixtures: Google, Apple, Outlook and school-site exports and 8
#               broken files give exactly the reviewed findings in
#               tests/data/*/*.expected (every check shown by some file)
#             - oracle: icskit reads the committed corpus (the exports, 24
#               calendars Python's icalendar wrote, 24 icskit wrote; 130 events)
#               exactly as icalendar 7.3.3 read it (tests/data/oracle/python.tsv)
#             - robustness: 40,000 random and mutated inputs without a panic,
#               findings ordered and capped, JSON one line; linear time on 16 MB
#               inputs (events, one long line, folds, nesting, unpaired END) and
#               in the number of zones, rule parts, dates and events written
#             - cli: check, show, make, checks, exit codes, JSON lines
#
# verify-full (needs python3 with venv and pip; network on the first run):
#   oracle    research/icskit/compare.sh: icalendar (pinned in
#             research/icskit/requirements.txt) re-reads the committed corpus
#             byte for byte, and both readers agree on 300 fresh calendars from
#             each writer
#   deep      a million fuzz inputs and 30,000 round-trip calendars

SHELL := /bin/bash
CARGO ?= cargo
ROOT := ../..
R := $(ROOT)/research/icskit
LOG := $(ROOT)/target/icskit-test.log

.PHONY: verify verify-full hygiene nostd wasm test oracle deep fixtures

verify: hygiene nostd wasm test

hygiene:
	@grep -qx '#!\[no_std\]' src/lib.rs || { echo 'icskit: src/lib.rs is not #![no_std]'; exit 1; }
	@grep -qx '#!\[forbid(unsafe_code)\]' src/lib.rs || { echo 'icskit: missing #![forbid(unsafe_code)]'; exit 1; }
	@if grep -rnwE 'unsafe' src --include=*.rs | grep -v 'forbid(unsafe_code)'; then echo 'icskit: unsafe in src/'; exit 1; fi
	@echo 'icskit: no_std, forbid(unsafe_code), no unsafe blocks'

nostd:
	$(CARGO) build -q -p icskit --lib --no-default-features

wasm:
	$(CARGO) build -q -p icskit --lib --no-default-features --target wasm32-unknown-unknown
	@echo 'icskit: wasm32-unknown-unknown no_std build ok'

test:
	@mkdir -p $(ROOT)/target
	$(CARGO) test -q --release -p icskit -- --nocapture --test-threads 4 > $(LOG) 2>&1 || { tail -60 $(LOG); exit 1; }
	@grep -oE '(fold|roundtrip|checks|fixtures|oracle|robustness|linear time|cli): .*' $(LOG) | sed 's/^/icskit: /'
	@grep -E '^test result' $(LOG) | awk '{p+=$$4; f+=$$6} END {print "icskit: " p " tests passed, " f " failed"}'

verify-full: verify oracle deep

oracle:
	@command -v python3 >/dev/null || { echo 'icskit: python3 missing, oracle skipped'; exit 0; }
	@bash $(R)/compare.sh 300

deep:
	ICSKIT_FUZZ=1000000 ICSKIT_SEEDS=30000 $(CARGO) test -q --release -p icskit --test robustness --test roundtrip -- --nocapture 2>&1 | grep -E 'robustness:|roundtrip:|panicked' | sed 's/^/icskit: /'; test $${PIPESTATUS[0]} -eq 0

# Rewrites the committed fixture files (shows where they come from).
fixtures:
	python3 -I $(R)/make_fixtures.py tests/data
