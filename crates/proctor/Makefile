# proctor gate (product bundle: CLI, WebAssembly module, the apps/proctor page).
# Run from the repository root as `make verify.proctor`, or here as `make verify`.
#
# verify (quick, no network; needs python3 and node; about 40 s on 4 vCPU warm):
#   hygiene    deny(unsafe_code) in lib.rs; `unsafe` only in src/wasm.rs (the exported
#              functions); bundle depends on workspace crates only (root Makefile)
#   test       cargo test --release:
#              - 80 schools cut short by a tiny MaxSAT budget report the cost of the
#                timetable they give
#              - 5,000 tiny schools (100,000 in verify-full), and a fifth as many with
#                electives (a grade sitting two exams in one period), against enumeration of
#                every timetable: assigned iff one exists, every answer passes the independent
#                checker (crates/proctor/src/check.rs reads the rules from the problem
#                alone), "optimal" answers cost what the best enumerated one costs (cost
#                recomputed in the test), every clash is unsatisfiable on its own, a clash
#                called minimal loses its clash when any one rule goes, every SAT clash
#                carries a DRAT proof that replays
#              - a fifth as many tiny schools whose rooms come from a seating (blockplan
#                exam-rooms): rooms used period by period with their own 정·부 posts, exams
#                (two grades' or none: students studying) and classes, the homeroom rule by
#                class, against the same enumeration
#              - a fifth as many tiny schools with parent proctors (부감독 only, never the
#                room of their child's class, their duties as offered), with and without a
#                seating's rooms, against the same enumeration
#              - 바뀐 곳만 고치기: a fifth as many tiny schools solved, then changed (a teacher
#                or parent away at a duty, a teacher exempt, one more 부감독, nothing) and
#                solved again from the first timetable: "optimal" repairs change the fewest
#                places any timetable keeping every rule does and are the fairest of those
#                (by enumeration), nothing changed gives the first timetable back post for
#                post, a clash means no timetable; a third as many random schools with a
#                teacher away for a day, compared with a timetable made afresh
#              - 지난 감독: a fifth as many tiny schools with duties from earlier exams (a
#                number, "2번", "1+3", 없음 or a blank counted as the others' average), against
#                the same enumeration, the fair shares moved by them; 3,000 random schools
#                whose shares one level explains (KKT: nobody under it could take more,
#                nobody over it was given any); the easy school solved twice with its counts
#                carried over spreads the full-time teachers' year within one duty
#              - 300 random schools of 6 to 60 teachers (3,000 in verify-full), and a third as
#                many with a seating's rooms and a third as many with parent proctors: every
#                answer checked, cost recomputed, same seed same JSON
#              - 맞바꾸기 찾기: half as many random schools (plain, seated, with parents), duties
#                drawn from each answer and from a less fair timetable: the offers are exactly
#                the moves (anyone covering, or swapping any of their duties) the checker passes
#                that leave the holder free then, each cost change recomputed, fairest first
#              - the three fixture schools: 여유 (roomy) and 빠듯 (tight) assigned, checked
#                and proven fairest; 불가능 (impossible) refused in words
#              - locks kept, hand edits re-checked, a previous timetable read by number
#                and by name (a teacher who left named on the list of changes, the Excel
#                sheet of changes), 3,000 mutated inputs through every operation without a
#                panic
#              - workbooks written by openpyxl read as their JSON, the template read back,
#                pasted tables and CP949 CSV, the Excel and calendar files read back, a
#                지난 감독 column read and its 누적 carried into the next exam's workbook
#              - golden.json: the native answers the Node test compares against
#   dist       apps/proctor/build.py --check: both committed pages are what src/ builds
#              around the committed engine, the engine sources did not change since, the
#              pages fit 1.5 MB, the stand-alone page names no external address
#   node       apps/proctor/tests/dist.test.js on the engine in the committed page and on
#              a fresh wasm32 build: golden.json matches byte for byte, the three schools
#              solved and timed in WebAssembly, memory comes back
#
# verify-full (needs require('playwright') with Chromium):
#   long       the tiny and random gates at 20 and 10 times the size
#   e2e        apps/proctor/tests/e2e.js opens both pages from disk: an Excel workbook,
#              the rule check, an assignment, a hand edit flagged and undone, a duty's
#              맞바꾸기 and 대신 맡기 offers equal to the CLI's swap (one of each taken: every
#              rule kept, a swap leaves every count as it was), three locks kept through a
#              re-assignment, the template, Excel and calendar downloads equal to the CLI
#              byte for byte, the work file opened again, the impossible school explained
#              and fixed with the suggested buttons, a pasted list, parent
#              proctors pasted and given 부감독 posts only (Excel equal to the CLI), then a
#              teacher away for a day fixed by 바뀐 곳만 고치기 (the posts that changed listed
#              and marked, Excel with its sheet of changes equal to the CLI), then the work
#              file put back as 지난 고사 감독 and the exam assigned again (year totals
#              within two duties, 누적 column, Excel equal to the CLI and read back as the
#              sum of both exams); zero network requests, no console errors

SHELL := /bin/bash
CARGO ?= cargo
ROOT := ../..
APP := $(ROOT)/apps/proctor
WASM := $(ROOT)/target/wasm32-unknown-unknown/release/proctor.wasm
LOG := $(ROOT)/target/proctor-test.log

.PHONY: verify verify-full hygiene test wasm dist node long e2e

verify: hygiene test wasm dist node

hygiene:
	@grep -qx '#!\[deny(unsafe_code)\]' src/lib.rs || { echo 'proctor: src/lib.rs lacks #![deny(unsafe_code)]'; exit 1; }
	@test "$$(grep -rlw unsafe src --include=*.rs)" = "src/wasm.rs" || { echo 'proctor: unsafe outside src/wasm.rs'; exit 1; }
	@echo 'proctor: deny(unsafe_code), unsafe only in the wasm exports'

test:
	@mkdir -p $(ROOT)/target
	@$(CARGO) test -q --release -p proctor -- --nocapture > $(LOG) 2>&1 || { tail -60 $(LOG); exit 1; }
	@grep -E '^\.*((tiny|random|seated|parents|repair|shares|year|swaps|mutated|golden|cut short):|fixture )' $(LOG) | cut -c1-260 | sed 's/^\.*/proctor: /'
	@echo "proctor: cargo test ok ($$(grep -c '^test result: ok' $(LOG)) suites: gate, io, golden, unit)"

wasm:
	$(CARGO) build -q --release -p proctor --lib --target wasm32-unknown-unknown
	@echo "proctor: wasm32 build ok ($$(wc -c < $(WASM)) bytes before stripping)"

dist:
	@python3 $(APP)/build.py --check

node: wasm
	@node $(APP)/tests/dist.test.js
	@node $(APP)/tests/dist.test.js --wasm $(WASM)

verify-full: verify long e2e

long:
	@set -o pipefail; PROCTOR_TINY=100000 PROCTOR_RANDOM=3000 $(CARGO) test -q --release -p proctor --test gate -- --nocapture 2>&1 | tee $(ROOT)/target/proctor-long.log | grep -E '^\.*(tiny|random|seated|parents|repair)|panicked|test result' | cut -c1-300 | sed 's/^\.*/proctor: /'

e2e:
	@node $(APP)/tests/e2e.js
