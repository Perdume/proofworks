# lockdiff gate. Run from the repository root as `make verify.lockdiff`,
# or here as `make verify`.
#
# verify (quick, no network; well under a minute):
#   hygiene   no_std + alloc, forbid(unsafe_code), no `unsafe` in src/
#   wasm      the library builds for wasm32-unknown-unknown without std
#   test      cargo test --release:
#             - oracle: every committed lockfile (13 written by npm 6, 8 and 12,
#               12 tampered) is read exactly as npm 12's Arborist reads it, and
#               the change lists between 18 fixture pairs equal node-semver's
#               (tests/data/oracle, tests/data/changes.tsv; research/lockdiff)
#             - formats: 71 Cargo.lock, uv.lock, poetry.lock, pdm.lock, hashed
#               requirements.txt, go.sum and go.mod files (fixtures, edge cases,
#               tampered copies) read as cargo metadata, uv, Poetry, PDM, pip
#               and go read them, refusals included
#             - semver: compare / diff / caret == node-semver on 8,852 pairs
#             - pep440: compare / level / Poetry caret == packaging and
#               poetry-core on 4,624 valid pairs; go versions: order and canonical
#               form == x/mod/semver and go/version on 2,809 pairs
#             - signals: each of 12 npm attacks and 21 Cargo/Python/Go edits
#               raises exactly its signals, every signal kind is covered,
#               honest changes raise none
#             - robustness: mutated lockfiles of every format never panic,
#               deep input is an error or read, 4x input costs ~4x time, the
#               bundled-dependency search is bounded
#             - cli: help, version, exit codes 0/1/2, one JSON line, stdin, --git
#
# verify-full also runs
#   oracle-drift  scripts/oracle-drift.sh lockdiff: npm 12.2.3 (pinned in
#                 research/lockdiff/package-lock.json), cargo, uv, Poetry, PDM,
#                 pip (pinned in research/lockdiff/python/requirements.txt) and
#                 go re-derive every committed oracle file in a scratch
#                 directory; any byte difference fails
#   realworld     research/lockdiff/realworld/realworld.py: 262 real lockfiles
#                 from 132 commits of 36 repositories (fetched once, ~140 MB,
#                 sha256-pinned), read by npm and by lockdiff, must be identical,
#                 and so must the 7,500 changes (node-semver vs lockdiff)

SHELL := /bin/bash
CARGO ?= cargo
ROOT := ../..
RES := $(ROOT)/research/lockdiff

.PHONY: verify verify-full hygiene wasm test oracle-drift realworld

verify: hygiene wasm test

hygiene:
	@grep -qx '#!\[no_std\]' src/lib.rs || { echo 'lockdiff: src/lib.rs is not #![no_std]'; exit 1; }
	@grep -qx '#!\[forbid(unsafe_code)\]' src/lib.rs || { echo 'lockdiff: missing #![forbid(unsafe_code)]'; exit 1; }
	@! grep -rnw unsafe src --include=*.rs || { echo 'lockdiff: unsafe in src/'; exit 1; }
	@echo 'lockdiff: no_std, forbid(unsafe_code), no unsafe blocks'

wasm:
	$(CARGO) build -q -p lockdiff --lib --no-default-features --target wasm32-unknown-unknown
	@echo 'lockdiff: wasm32-unknown-unknown no_std build ok'

LOG := $(ROOT)/target/lockdiff-test.log
test:
	@mkdir -p $(ROOT)/target
	$(CARGO) test -q --release -p lockdiff -- --nocapture > $(LOG) 2>&1 || { tail -60 $(LOG); exit 1; }
	@grep -oE '(inventories|formats|changes|semver|pep440|go versions|signals|tampered|mutations|4k packages|16k packages|400-level chain|Cargo.lock 4k|requirements.txt 4k|go.sum 4k)[ :].*' $(LOG)

verify-full: verify oracle-drift realworld

oracle-drift:
	@$(ROOT)/scripts/oracle-drift.sh lockdiff

realworld:
	@test -d $(RES)/node_modules/npm || (cd $(RES) && npm ci --ignore-scripts --no-audit --no-fund --loglevel=error)
	$(CARGO) build -q --release -p lockdiff --bins --examples
	python3 -I $(RES)/realworld/realworld.py
