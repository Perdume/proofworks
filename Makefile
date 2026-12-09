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
#
# A crate takes part by shipping crates/<crate>/Makefile with `verify` and
# `verify-full` targets. Those targets run from inside the crate directory.
# Crates run one after another, in name order, so logs stay readable.

CRATES := $(sort $(patsubst crates/%/Makefile,%,$(wildcard crates/*/Makefile)))

.PHONY: verify verify-full hygiene list
verify: $(CRATES:%=verify.%)
verify-full: $(CRATES:%=verify-full.%)
hygiene: $(CRATES:%=hygiene.%)

list:
	@printf '%s\n' $(CRATES)

hygiene.%:
	@scripts/hygiene.sh $*

verify.%: hygiene.%
	@echo "==> verify $*"
	@$(MAKE) --no-print-directory -C crates/$* verify
	@echo "==> verify $*: PASS"

verify-full.%: hygiene.%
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
