# Root gate for the proofworks workspace.
#
#   make verify          quick gate of every crate (each crate: <= 60 s on 4 vCPU)
#   make verify-full     slow gates (long searches, big corpora, oracle re-runs)
#   make verify.<crate>  one crate's quick gate, e.g. `make verify.tarsync`
#   make hygiene         zero external dependencies for every crate
#   make oracle-drift    re-run every pinned oracle and diff against the committed
#                        corpora (also part of verify-full; no Rust needed)
#   make oracle-drift.<crate>  one crate, e.g. `make oracle-drift.base32`
#   make list            crates that take part in the gate
#   make publish-check   crates.io readiness: manifest lint + `cargo publish --dry-run`
#                        of every crate (RELEASING.md)
#   make cli             every binary follows the command-line conventions (CLI.md)
#   make lean            Lean 4 proofs in lean/: `lake build --wfail` (lean/README.md;
#                        needs elan, not part of `make verify`)
#   make skills          agent skills in skills/: build the binaries their examples run,
#                        then check format, links, evals and every console example
#                        (scripts/skills-check.py, skills/README.md)
#   make layout          candidate reports (CANDIDATES*.md) sit only in candidates/
#                        (scripts/layout.sh, candidates/README.md); part of `make verify`
#
# A crate takes part by shipping crates/<crate>/Makefile with `verify` and
# `verify-full` targets. Those targets run from inside the crate directory.
# Crates run one after another, in name order, so logs stay readable.

CRATES := $(sort $(patsubst crates/%/Makefile,%,$(wildcard crates/*/Makefile)))

.PHONY: verify verify-full hygiene list toolchain publish-check cli skills layout lean
verify: layout $(CRATES:%=verify.%)
verify-full: $(CRATES:%=verify-full.%)
hygiene: $(CRATES:%=hygiene.%)

list:
	@printf '%s\n' $(CRATES)

hygiene.%:
	@scripts/hygiene.sh $*

layout:
	@scripts/layout.sh

lean:
	@$(MAKE) --no-print-directory -C lean verify

publish-check:
	@python3 scripts/release.py check

cli:
	@python3 scripts/cli-conformance.py

skills:
	@command -v cargo >/dev/null || { echo 'skills: cargo not found (install Rust 1.85+ via rustup)'; exit 1; }
	@python3 scripts/test_skills_check.py
	@python3 scripts/skills-check.py --build

# Every crate gate except sortnet builds the library for wasm32. Without the
# target installed that step fails with an opaque "can't find crate for `core`",
# so say what is missing before any crate runs.
WASM_LIBDIR := $(shell rustc --print sysroot 2>/dev/null)/lib/rustlib/wasm32-unknown-unknown
toolchain:
	@command -v cargo >/dev/null || { echo 'toolchain: cargo not found (install Rust 1.85+ via rustup)'; exit 1; }
	@test -d "$(WASM_LIBDIR)" || { echo 'toolchain: the wasm32-unknown-unknown target is not installed; run: rustup target add wasm32-unknown-unknown'; exit 1; }

verify.%: hygiene.% toolchain
	@echo "==> verify $*"
	@$(MAKE) --no-print-directory -C crates/$* verify
	@echo "==> verify $*: PASS"

verify-full.%: hygiene.% toolchain
	@echo "==> verify-full $*"
	@$(MAKE) --no-print-directory -C crates/$* verify-full
	@echo "==> verify-full $*: PASS"

# Oracle drift (scripts/oracle-drift.sh): crates whose tests compare against a
# recorded oracle corpus. Exit 1 = drift, exit 2 = oracle could not run here.
ORACLE_CRATES := $(shell scripts/oracle-drift.sh --list)
.PHONY: oracle-drift
oracle-drift: $(ORACLE_CRATES:%=oracle-drift.%)

oracle-drift.%:
	@scripts/oracle-drift.sh $*
