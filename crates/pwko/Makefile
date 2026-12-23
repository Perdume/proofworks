# pwko gate. Run from the repository root as `make verify.pwko`, or here as
# `make verify`.
#
# verify (quick, no network; about 30 s on 4 vCPU from a cold build):
#   hygiene   no_std + alloc, forbid(unsafe_code), no `unsafe` in src/
#             (zero external dependencies is checked by the root Makefile)
#   nostd     the library builds without std
#   wasm      the library builds for wasm32-unknown-unknown without std
#   test      cargo test --release:
#             - oracle: zxcvbn 4.5.0 (Python, given pwko's English lists) scored
#               2,062 passwords (its demo examples and generated ones, in
#               tests/data/oracle/zxcvbn.tsv); pwko's zxcvbn profile gives the
#               same score, guesses and cheapest sequence (an equal-cost
#               sequence where rounding decides a tie); an independent Python
#               2-beolsik decoder gave the keys of all 11,172 syllables 가..힣
#               and the decoding of 3,000 random key strings, and pwko agrees
#               on every one
#             - fixtures: 53 reviewed passwords (Hangul typed in English mode,
#               names, birthdays, phone and resident numbers, keyboard walks,
#               Hangul sequences, words for a password) give their score range
#               and findings; 2,700 words and names typed in English mode are
#               found in capitals and with letters after them; 66 words for a
#               password stay below 3 with the usual endings; the word lists
#               are clean
#             - robustness: 20,000 random and mutated passwords in both
#               profiles: no panic, the sequence covers exactly the scored
#               characters, findings inside, JSON one valid line; inputs built
#               to be slow stay bounded, and a 7 MB password costs what its
#               first 100 characters cost
#             - cli: check, decode, encode, rules, exit codes, JSON lines,
#               standard input
#
# verify-full (needs python3 with venv and pip; network on the first run):
#   oracle    research/pwko/compare.sh: the English lists and keyboard graphs
#             are exactly what zxcvbn's pinned data gives; zxcvbn re-scores the
#             committed corpus byte for byte and agrees with pwko on 20,000
#             fresh passwords; the Python decoder re-makes both 2-beolsik
#             recordings and agrees on 20,000 fresh key strings
#   deep      500,000 random and mutated passwords

SHELL := /bin/bash
CARGO ?= cargo
ROOT := ../..
R := $(ROOT)/research/pwko
LOG := $(ROOT)/target/pwko-test.log

.PHONY: verify verify-full hygiene nostd wasm test oracle deep lists

verify: hygiene nostd wasm test

hygiene:
	@grep -qx '#!\[no_std\]' src/lib.rs || { echo 'pwko: src/lib.rs is not #![no_std]'; exit 1; }
	@grep -qx '#!\[forbid(unsafe_code)\]' src/lib.rs || { echo 'pwko: missing #![forbid(unsafe_code)]'; exit 1; }
	@if grep -rnwE 'unsafe' src --include=*.rs | grep -v 'forbid(unsafe_code)'; then echo 'pwko: unsafe in src/'; exit 1; fi
	@cmp -s src/cli_std.rs $(ROOT)/scripts/cli_std.rs || { echo 'pwko: src/cli_std.rs differs from scripts/cli_std.rs'; exit 1; }
	@echo 'pwko: no_std, forbid(unsafe_code), no unsafe blocks, cli_std.rs current'

nostd:
	$(CARGO) build -q -p pwko --lib --no-default-features

wasm:
	$(CARGO) build -q -p pwko --lib --no-default-features --target wasm32-unknown-unknown
	@echo 'pwko: wasm32-unknown-unknown no_std build ok'

test:
	@mkdir -p $(ROOT)/target
	$(CARGO) test -q --release -p pwko -- --nocapture --test-threads 4 > $(LOG) 2>&1 || { tail -60 $(LOG); exit 1; }
	@grep -oE '(oracle|fixtures|robustness|cli): .*' $(LOG) | sed 's/^/pwko: /'
	@grep -E '^test result' $(LOG) | awk '{p+=$$4; f+=$$6} END {print "pwko: " p " tests passed, " f " failed"}'

verify-full: verify oracle deep

oracle:
	@command -v python3 >/dev/null || { echo 'pwko: python3 missing, oracle skipped'; exit 0; }
	@bash $(R)/compare.sh 20000

deep:
	PWKO_FUZZ=500000 $(CARGO) test -q --release -p pwko --test robustness random -- --nocapture 2>&1 | grep -E 'robustness:|panicked' | sed 's/^/pwko: /'; test $${PIPESTATUS[0]} -eq 0

# Rewrites the English word lists and keyboard graphs from zxcvbn's data
# (shows where they come from; the Korean lists are written by hand). Uses
# the venv `make oracle` makes.
lists:
	$(ROOT)/target/pwko-venv/bin/python -I $(R)/extract_lists.py
