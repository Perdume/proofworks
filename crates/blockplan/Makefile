# blockplan gate (product bundle: blockmodel + satkit + xlsxread + xlslegacy + zipkit + hanenc
# + ooxml). Run from the repository root as `make verify.blockplan`, or here as `make verify`.
#
# verify (quick, no network, no browser):
#   hygiene  unsafe code only in src/wasm.rs (the WASM exports); the bundle's
#            zero-external-dependency rule is checked by the root Makefile
#   wasm     the library builds for wasm32-unknown-unknown (the page's engine)
#   test     cargo test --release:
#            - import: made-up registrations of 30-240 students in every shape (a column per
#              course with O, ○, V, ✓, 1 or 신청; course names in the cells; a row per choice;
#              a Google Forms export with a checkbox answer, a resubmission and a spelling
#              without the space) and file kind (CP949 CSV, .xlsx, binary .xls in a compound
#              file, HTML and Excel 2003 XML saved as .xls, a pasted range) come in as the same
#              students and choices; 학년·반·번호 make the 학번; refusals in plain Korean; the
#              drafted project survives a JSON round trip
#            - solve: every plan reported along the way and the answer pass the engine's
#              checker at the cost reported; 240 students in 6 blocks: proven optimum (0 left
#              out); 240 students in 5 blocks (as many blocks as choices): at most 12 left out
#              with a 4,000-poll budget (plain linear search leaves 25 with 4,800); the same
#              budget gives the same plan; a 2 s limit ends in time; a small school gets a
#              lower bound from core-guided search; a plan to start from is the floor (solved
#              again after fixing a course: never worse, the course stays; a plan that does not
#              fit is set aside); "every choice must be placed" that cannot be is relaxed and
#              says so; contradicting settings give no plan; no time, no plan
#            - explain: a full section, a course that did not open, a clash with a move that
#              makes room, a seat the plan already has, no move that would empty a section
#            - whatif: what one more section, seat or classroom buys; two small schools word
#              for word (a section that needs its own room, a bigger class); on 180 students
#              in 5 blocks of 8 rooms every change's edit of the JSON gives the settings it
#              was solved with, the plan on screen fits them leaving out as many, every plan
#              passes the checker, a plan that does not need its change counts for the
#              unchanged settings, a section with its room that used only the room leaves
#              out as many as that room; the JSON answer the same twice, sorted by gain, each
#              plan checked against the project with its edit; refusals in plain Korean
#            - ops: registration .xlsx -> project -> solve -> a hand edit re-checked (the seat it
#              left is found) -> workbook with six sheets read back cell for cell, same bytes
#              twice; errors in plain Korean
#            - exam: 600 random small weeks against every timetable there is (the encoding's
#              cost is the checker's on each; the solver's answer is the optimum; the reasons
#              never claim too much), the reasons word for word, a 240-student school after
#              its block plan (proven optimum; common exams each alone in a period; a fixed
#              exam and a start timetable as the floor), a 400-student school with courses in
#              two blocks (the annealing phase at least a quarter better than plain linear
#              search with the same budget, the same budget the same timetable), too few
#              periods said before solving; in the library, e^-x against exp and the
#              annealing's counts against the checker after every move, school days from a
#              first day
#            - seating: 3,000 random small weeks, one room for the week or a room for each
#              period, against every seating there is (the bound never claims too much and
#              says no exactly when nothing keeps the rules; the search finds the fewest
#              proctors, then the fewest pairs; the checker counts as the test does), the
#              reasons word for word, a week worked out by hand both ways, a grade whose
#              electives scatter (a room for each period meets the bound, a quarter or more
#              below one room for the week), three grades in their own classrooms at the
#              bound, JSON round trips
#            - proctor: the proctoring workbook read by the proctor app's own reader, a
#              teacher list added, the rota assigned by its solver and checked; against
#              blockplan's timetable no teacher on duty while their own exam (electives side
#              by side included) is sat
#            - cli: import, bound, solve, check, whatif, xlsx, wcnf and the exam commands
#              with CLI.md's exit codes
#   app      apps/blockplan/dist is fresh (rebuilt from src/ around its compressed WASM) and
#            under 1.5 MB; the page's own inflater = zlib = DecompressionStream; the WASM inside
#            dist/blockplan.html, run in Node, reads the example school in three shapes as the
#            CLI does and gives the CLI's counts, plan (deterministic poll budget), check and
#            .xlsx bytes; solving again from that plan = CLI --start, never worse; the exam
#            week of that plan drafted, bounded, solved, checked and written (both workbooks)
#            as the CLI does, and a week the annealing works on with the CLI's timetable;
#            what one change would buy on a small school = CLI whatif, word after each
#            search, the best change's plan checked with its edit made; bad input answers
#            {"error"} in Korean; a 2 s time limit ends on time
#
# verify-full: verify, then the slow tests (BLOCKPLAN_FULL=1): the tight school against plain
#   linear search with the same budget, and the README table of five made-up schools; then
#   (needs Playwright + Chromium) rebuild the WASM and dist, and
#   e2e      both editions in Chromium from file:// (one with the page's own inflater):
#            example school, blocks and rules, a new registration and a pasted range over it
#            (settings kept), stop a long search, solve, look a student up, fix a course and
#            solve around it, .xlsx = CLI bytes, project file round trip; then the exam
#            timetable of that plan (named days, common exams, a course without one, a fixed
#            exam, solved again from it, a hand move onto a clash and solved away, .xlsx and
#            the proctoring workbook = CLI bytes, that workbook dropped into the proctor page
#            with a teacher list and assigned, project file round trip); a course cut to one
#            section, solved, what-if run, one more section of it taken (the setting shows
#            1~2, the plan on screen = its plan = CLI check); 0 network requests, 0 console
#            errors

SHELL := /bin/bash
CARGO ?= cargo
PY ?= python3
NODE ?= node
ROOT := ../..
APP := $(ROOT)/apps/blockplan
BIN := $(ROOT)/target/release/blockplan
LOG := $(ROOT)/target/blockplan-test.log

.PHONY: verify verify-full hygiene wasm test app dist e2e

verify: hygiene wasm test app

hygiene:
	@grep -qx '#!\[deny(unsafe_code)\]' src/lib.rs || { echo 'blockplan: src/lib.rs lacks #![deny(unsafe_code)]'; exit 1; }
	@! grep -rln 'allow(unsafe_code)' src --include=*.rs | grep -vx 'src/wasm.rs' || { echo 'blockplan: unsafe allowed outside src/wasm.rs'; exit 1; }
	@echo 'blockplan: unsafe code only in src/wasm.rs (WASM exports)'

wasm:
	$(CARGO) build -q --release --lib -p blockplan --target wasm32-unknown-unknown
	@echo "blockplan: wasm32 build $$(wc -c < $(ROOT)/target/wasm32-unknown-unknown/release/blockplan.wasm) bytes"

test:
	@mkdir -p $(ROOT)/target
	$(CARGO) test -q --release -p blockplan -- --nocapture > $(LOG) 2>&1 || { tail -60 $(LOG); exit 1; }
	@grep -E '^test result' $(LOG) | awk '{p+=$$4; f+=$$6} END {print "blockplan: " p " tests passed, " f " failed"}'
	@grep -oE 'what-if: .*|seating: .*|(school|tight|small) [0-9]+x.*|plain linear search, .*|\| (school|[0-9]+ students).*|[0-9]+ exams in [0-9]+ periods .*' $(LOG) | sed 's/^/blockplan: /' || true

app:
	$(CARGO) build -q --release -p blockplan
	$(PY) $(APP)/build.py --check
	@if command -v $(NODE) >/dev/null; then $(NODE) $(APP)/tests/node_wasm.mjs $(APP)/dist $(BIN); else echo 'blockplan: node missing, app engine check skipped'; fi

verify-full: hygiene wasm
	@mkdir -p $(ROOT)/target
	BLOCKPLAN_FULL=1 $(CARGO) test -q --release -p blockplan -- --nocapture > $(LOG) 2>&1 || { tail -60 $(LOG); exit 1; }
	@grep -E '^test result' $(LOG) | awk '{p+=$$4; f+=$$6} END {print "blockplan: " p " tests passed, " f " failed"}'
	@grep -oE 'what-if: .*|seating: .*|(school|tight|small) [0-9]+x.*|plain linear search, .*|\| (school|[0-9]+ students).*' $(LOG) | sed 's/^/blockplan: /' || true
	$(MAKE) --no-print-directory app dist e2e

dist:
	$(PY) $(APP)/build.py
	@git -C $(ROOT) diff --quiet -- apps/blockplan/dist || echo 'blockplan: note: rebuilding the WASM here changed dist/ (toolchain difference); the committed dist still passed `app`'

e2e:
	$(NODE) $(APP)/tests/e2e.mjs $(APP)/dist $(BIN)
