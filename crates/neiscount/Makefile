# neiscount gate. Run from the repository root as `make verify.neiscount`, or here
# as `make verify`.
#
# verify (quick, no network; about 30 s on 4 vCPU from a cold build):
#   hygiene    no_std + alloc, forbid(unsafe_code), no `unsafe` in src/
#              (zero external dependencies is checked by the root Makefile)
#   nostd      the library builds without the `std` feature
#   wasm       the library builds for wasm32-unknown-unknown without std
#   test       cargo test --release:
#              - documented: 24 character kinds counted under Enter = 1 and Enter = 2;
#                the limit tables of every edition, typed in a second time from the guides
#              - trim: 20,000 random cuts keep the byte promise and prefer sentence ends
#              - oracle: the rules files and 400 random TOML documents are read exactly
#                as Python's tomllib reads them
#              - corpus: >= 20 positive and >= 20 negative sentences per category,
#                recall and false alarms pinned in tests/data/rates.tsv
#              - holdout: sentences written after tuning, pinned in rates-holdout.tsv
#              - robustness: 30,000 random texts and 3,000 mutated rules files, no panic
#              - linear time: 8x the input costs under 16x the time (check and its JSON),
#                adversarial and plain text
#              - json: byte, character and UTF-16 offsets of findings
#              - cli: count, check, trim, limits, rules and their exit codes
#
# verify-full (needs python3; the last step needs network and pdftotext):
#   drift      re-derive rules/universities.toml, tests/data/toml-oracle.txt and
#              tests/data/toml-rules.txt and diff them against the committed copies
#   guides     download the seven 기재요령 PDFs (SHA-256 pinned) and find every cited
#              limit, byte footnote, item marker and category word on its page

SHELL := /bin/bash
CARGO ?= cargo
ROOT := ../..
R := $(ROOT)/research/neiscount

.PHONY: verify verify-full hygiene nostd wasm test drift guides

verify: hygiene nostd wasm test

hygiene:
	@grep -qx '#!\[no_std\]' src/lib.rs || { echo 'neiscount: src/lib.rs is not #![no_std]'; exit 1; }
	@grep -qx '#!\[forbid(unsafe_code)\]' src/lib.rs || { echo 'neiscount: missing #![forbid(unsafe_code)]'; exit 1; }
	@! grep -rnw unsafe src --include=*.rs || { echo 'neiscount: unsafe in src/'; exit 1; }
	@echo 'neiscount: no_std, forbid(unsafe_code), no unsafe blocks'

nostd:
	$(CARGO) build -q -p neiscount --lib --no-default-features
	@echo 'neiscount: no_std + alloc build ok'

wasm:
	$(CARGO) build -q -p neiscount --lib --no-default-features --target wasm32-unknown-unknown
	@echo 'neiscount: wasm32-unknown-unknown no_std build ok'

LOG := $(ROOT)/target/neiscount-test.log
test:
	@mkdir -p $(ROOT)/target
	$(CARGO) test -q --release -p neiscount -- --nocapture --test-threads 4 > $(LOG) 2>&1 || { tail -60 $(LOG); exit 1; }
	@grep -oE '(documented|trim|oracle|corpus|holdout|robustness|linear time|json|cli):.*' $(LOG)

verify-full: verify drift guides

drift:
	@python3 -I $(R)/universities.py check
	@python3 -I $(R)/toml_oracle.py check tests/data/toml-oracle.txt
	@echo 'neiscount: university dictionary and tomllib corpora re-derived, no drift'

guides:
	@python3 -I $(R)/guides.py check
