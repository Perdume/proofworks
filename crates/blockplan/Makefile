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
#              lower bound from core-guided search; "every choice must be placed" that cannot
#              be is relaxed and says so; contradicting settings give no plan; no time, no plan
#            - explain: a full section, a course that did not open, a clash with a move that
#              makes room, a seat the plan already has, no move that would empty a section
#            - ops: registration .xlsx -> project -> solve -> a hand edit re-checked (the seat it
#              left is found) -> workbook with six sheets read back cell for cell, same bytes
#              twice; errors in plain Korean
#            - cli: import, bound, solve, check, xlsx and wcnf with CLI.md's exit codes
#
# verify-full: verify, then the slow tests (BLOCKPLAN_FULL=1): the tight school against plain
#   linear search with the same budget, and the README table of five made-up schools

SHELL := /bin/bash
CARGO ?= cargo
ROOT := ../..
LOG := $(ROOT)/target/blockplan-test.log

.PHONY: verify verify-full hygiene wasm test

verify: hygiene wasm test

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
	@grep -oE '(school|tight|small) [0-9]+x.*|plain linear search, .*|\| (school|[0-9]+ students).*' $(LOG) | sed 's/^/blockplan: /' || true

verify-full: hygiene wasm
	@mkdir -p $(ROOT)/target
	BLOCKPLAN_FULL=1 $(CARGO) test -q --release -p blockplan -- --nocapture > $(LOG) 2>&1 || { tail -60 $(LOG); exit 1; }
	@grep -E '^test result' $(LOG) | awk '{p+=$$4; f+=$$6} END {print "blockplan: " p " tests passed, " f " failed"}'
	@grep -oE '(school|tight|small) [0-9]+x.*|plain linear search, .*|\| (school|[0-9]+ students).*' $(LOG) | sed 's/^/blockplan: /' || true
