# research/corsguard/frameworks: framework CORS middleware, measured (README.md).
#
#   make verify        offline gate (< 1 s): results/*.tsv complete and pinned,
#                      TABLE.md current, every browser row agrees with the
#                      committed Chromium replay
#   make regen         install the pinned frameworks, re-run every probe and the
#                      Chromium replay, rewrite results/, browser/chromium.tsv, TABLE.md
#   make oracle-drift  re-run probes and replay into $(OUT)/drift and diff
#                      against the committed files (last line VERIFIED or DRIFT)
#
# regen and oracle-drift need network once (PyPI, npm, Go proxy, Maven
# Central), python3, node + npm, go, java + javac + mvn, nginx, Playwright with
# its Chromium, and permission to bind 127.0.0.1:80 and :443 for the replay.

OUT ?= /tmp/corsguard-frameworks
export PATH := $(PATH):/usr/sbin
export NODE_PATH ?= $(shell npm root -g 2>/dev/null)

.PHONY: verify verify-full build regen oracle-drift
verify:
	@python3 -I check.py

verify-full: verify oracle-drift

build:
	@./build.sh $(OUT)

regen: build
	python3 run.py --out $(OUT)
	python3 browser/replay.py
	python3 table.py
	python3 -I check.py

oracle-drift: build
	@rm -rf $(OUT)/drift && mkdir -p $(OUT)/drift
	@python3 run.py --out $(OUT) --results $(OUT)/drift/results
	@python3 browser/replay.py --tsv $(OUT)/drift/chromium.tsv
	@if diff -r results $(OUT)/drift/results && diff browser/chromium.tsv $(OUT)/drift/chromium.tsv; \
	then echo VERIFIED; else echo DRIFT; exit 1; fi
