# devfacts gate. Run from the repository root as `make verify.devfacts`, or
# here as `make verify`.
#
# verify (quick, no network; needs git and python3 on PATH; about 25 s warm):
#   hygiene   forbid(unsafe_code) in the library and the binary, no `unsafe`
#             in src/. The root gate (scripts/hygiene.sh, bundle rule) checks
#             that every dependency is a crate of this workspace.
#   test      cargo test --release:
#             - oracle: gitignore_check against `git check-ignore -v -n
#               --no-index` + `git ls-files` on random working trees;
#               gitignore_whatif against `git ls-files -o -i --exclude-standard`
#               on a copy with the edit written; ignorespec's recorded git
#               answers, ecfg's EditorConfig-core corpus and codeowners'
#               hmarr/codeowners corpus replayed through the tools on disk
#             - oracle (robots.txt): robotsguard's recorded corpus (4,101
#               files, 27,576 queries; google/robotstxt and five pinned
#               CPythons) through robots_check, half as text and half from
#               disk; 400 fresh files through robots_check and the
#               urllib.robotparser of the python3 on PATH
#             - oracle (CORS): corsguard's 3,441 cases recorded from Chromium
#               158 (requests, sent headers, outcome, readable headers,
#               console message) through cors_check as JSON arguments; its
#               requirements and fixes, written back into the responses, make
#               the requests readable
#             - oracle (CSP): cspguard's 6,750 cases and 42 of devfacts' own,
#               recorded from Chromium 158 (console messages, JavaScript
#               errors, what ran or was requested), through csp_check as JSON
#               arguments; its fixes, written back into the arguments, leave
#               no violation, and the 4,652 fixed pages recorded from Chromium
#               log none
#             - oracle: cron_schedule on cronspec's recorded cronie, robfig/cron
#               (Kubernetes) and Quartz runs; semver_check on node-semver 7.8.6
#               satisfies/desugar/maxSatisfying; license_check on npm
#               spdx-expression-parse 5.0.0 and spdx-satisfies 6.0.1;
#               k8s_quantity on apimachinery v0.37.3 parse/String()/Cmp
#             - oracle: url_resolve on uriref's join corpus (10,480 pairs; real
#               CPython 3.13 urljoin and go1.24.13 ResolveReference answers),
#               every cause checked against the readers' answers there and on
#               random pairs
#             - oracle: test_matrix check against a brute-force count over every
#               valid row of random constrained models; generate and check
#               against the `covarr gen` / `covarr check` command line (built
#               into target/devfacts-oracle) and generated tables through
#               `covarr verify` and covarr's Python verify_ca.py
#             - oracle (lockfiles): lockdiff's 18 npm 6/8/12 lockfile pairs
#               (node-semver change lists) through lockfile_diff as texts,
#               commit vs working tree and commit vs commit; its 33 tampered
#               npm, yarn and pnpm lockfiles raise exactly their signals through git
#             - oracle (HTTP caching): httpcache's corpus (6,036 scenarios,
#               npm http-cache-semantics 4.3.0's own answers) through
#               http_cache_check, number for number; its 59 exchanges
#               replayed in Chromium 158 (43 as Chromium answered, 16
#               departures each with a chromium note); every timeline
#               re-evaluated second by second
#             - oracle: date_format against datefmt's recorded runs of
#               java.time, SimpleDateFormat, ICU4J, date-fns, glibc, CPython,
#               Ruby and PHP (267,932 outputs, through `renders` and
#               `other_dialects`)
#             - oracle (text length): textmeasure's recordings through
#               text_measure: Intl.Segmenter (15,000 strings), twitter-text
#               3.1.0 (conformance + 8,000), Twilio's SMS calculator, CPython
#               cp949/euc_kr, Chromium EUC-KR form bytes, and 6,592 inserts
#               into MySQL, PostgreSQL, SQL Server and Oracle; every cut fits
#               when measured again
#             - oracle (Python requirements): verdiff's PEP 508 corpus through
#               python_requirement_check: Requirement() on 7,977 strings,
#               Marker.evaluate() on 3,441 markers x 16 environments and
#               SpecifierSet.filter() on 3,609 lists x 3 pre-release policies,
#               all recorded from packaging 26.3 (pip 26.3's vendored copy)
#             - oracle (Python wheels): wheeltags' corpus through wheel_compat:
#               5,483 file names (packaging 26.3), 2,336 real tag strings x 34
#               environments ranked as pip 26.3 ranks them, and the wheel 38
#               `pip install --dry-run` scenarios picked
#             - oracle (git configuration): gitconfig_explain against git
#               2.43 on PATH, run in throwaway homes: every value and its
#               file and line against `git config --list --show-origin
#               --show-scope` on 120 random homes with includes and
#               includeIf, and which includes git read; insteadOf and
#               pushInsteadOf results against `git ls-remote --get-url` and
#               `git remote get-url [--push] --all` (420 cases); the credential
#               helpers git runs, traced (300 cases); alias failures
#               against git's exit status and message (150 cases); author
#               and committer against `git var` (140 cases)
#             - oracle (Docker Compose): composespec's recorded corpus (4,627
#               cases, docker compose v5.8.1's own config command) written to
#               disk and asked through compose_config: the tool equals the
#               engine on every case and docker compose on all 4,596 that the
#               engine supports and a root can ask
#             - oracle (globs): globdiff's recorded corpora (889,610 answers of
#               minimatch, picomatch, bash, git, EditorConfig core, CPython, Go
#               and BuildKit; 34,788 of the GitHub filter model) through
#               glob_match; github.com's 413 workflows and 8,195 pushes through
#               github_filter; random .gitignore files read from disk against
#               `git check-ignore -v -n --no-index` (verdict and line); 800
#               multi-line .dockerignore files recorded through BuildKit's
#               patternmatcher + fsutil walk
#             - oracle (patches): patchguard's 2,300-case drift benchmark x 3
#               patch kinds through patch_apply = engine verdicts, applied bytes
#               = the recorded git apply 2.43 results, tallies = patchguard's
#               bench/BENCH.md; 2,850 drift runs = `patchguard apply --check
#               --json` (the CLI is built first, PATCHGUARD_BIN), every applied
#               run = live `git apply` bytes, diff_unique = `patchguard diff`;
#               a `git diff -M -C` multi-file patch leaves the tree git apply
#               leaves, modes included
#             - contract: every structured result matches its outputSchema,
#               every schema stays in mcpserve's validator subset, the root
#               cannot be left, whatif and lockfile_diff write nothing, the binary speaks MCP
#               over stdio, the command line keeps its exit statuses, every
#               console example in README.md reproduces byte for byte;
#               patch_apply writes all files or none, refuses `..`, absolute
#               paths, .git and symbolic links, and 3,000 mutated patches cause
#               no internal error, no write outside the root, no partial write
# No wasm32 build: the tools read the file system and the binary serves
# stdio, so the crate is std-only by design (the engines it wraps keep their
# own wasm32 gates).
#
# verify-full: the git oracles again on ten times as many trees and edits,
# and the live robotparser oracle on ten times as many files, from a seed
# never recorded (the current hour unless ORACLE_SEED is given), and
# live-schedule: random ranges, versions, SPDX expressions and policies
# sent to `devfacts mcp` over stdio and compared with the real npm packages
# (needs node + npm and the npm registry on the first run), plus fresh
# quantities and pairs labelled by the pinned apimachinery oracle (needs Go;
# network on the first oracle build), and
# dockerignore-live: glob_match against BuildKit's .dockerignore reading on
# 800 fresh random multi-line files from the same seed
# (research/devfacts/glob/gen_dockerignore.py; needs Go, and network for the
# first module download), and
# datefmt-live: date_format against the eight date libraries run now on fresh
# patterns and instants from the same seed (research/devfacts/datefmt/
# gen_live.py, then research/datefmt/record.sh; needs java + javac 21, node +
# npm 22, python3 3.13, ruby 3.3, php 8.3, gcc, curl, and network for the
# first ICU4J and date-fns download), and
# csp-live: the CSP cases, devfacts' extra cases and the fixed pages run in
# Chromium now (research/devfacts/csp/console.js, Playwright 1.63.0 from npm
# ci; the browser is downloaded if Playwright has none) and compared with
# csp_check as the recorded ones are; needs node + npm 22 and network on the
# first run.

SHELL := /bin/bash
CARGO ?= cargo
ROOT := ../..
ORACLE_SEED ?= $(shell date +%Y%m%d%H)

.PHONY: verify verify-full hygiene tools test oracle-full live-schedule datefmt-live dockerignore-live csp-live

verify: hygiene tools test

hygiene:
	@grep -qx '#!\[forbid(unsafe_code)\]' src/lib.rs || { echo 'devfacts: src/lib.rs is missing #![forbid(unsafe_code)]'; exit 1; }
	@grep -qx '#!\[forbid(unsafe_code)\]' src/main.rs || { echo 'devfacts: src/main.rs is missing #![forbid(unsafe_code)]'; exit 1; }
	@! grep -rnE '\bunsafe[[:space:]]*(\{|fn\b|impl\b|trait\b|extern\b)' src --include=*.rs || { echo 'devfacts: unsafe in src/'; exit 1; }
	@echo 'devfacts: forbid(unsafe_code), no unsafe blocks'

tools:
	@command -v git >/dev/null || { echo 'devfacts: the oracle tests need git on PATH'; exit 1; }
	@command -v python3 >/dev/null || { echo 'devfacts: the README examples need python3 on PATH'; exit 1; }

LOG := $(ROOT)/target/devfacts-test.log
test:
	@mkdir -p $(ROOT)/target
	$(CARGO) build -q --release -p patchguard --bin patchguard
	PATCHGUARD_BIN=$(abspath $(ROOT)/target/release/patchguard) $(CARGO) test -q --release -p devfacts -- --nocapture > $(LOG) 2>&1 || { tail -60 $(LOG); exit 1; }
	@grep -oE '(oracle|documented|protocol|contract):.*' $(LOG)

verify-full: verify oracle-full live-schedule dockerignore-live datefmt-live csp-live

FULL_LOG := $(ROOT)/target/devfacts-oracle-full.log
oracle-full:
	DEVFACTS_ORACLE_SEED=$(ORACLE_SEED) DEVFACTS_ORACLE_REPOS=600 DEVFACTS_ORACLE_EDITS=2000 \
	  $(CARGO) test -q --release -p devfacts --test gitignore_oracle -- --nocapture > $(FULL_LOG) 2>&1 || { tail -60 $(FULL_LOG); exit 1; }
	@grep -oE 'oracle:.*' $(FULL_LOG)
	DEVFACTS_ORACLE_SEED=$(ORACLE_SEED) DEVFACTS_ROBOTS_FILES=4000 \
	  $(CARGO) test -q --release -p devfacts --test robots_oracle live -- --nocapture > $(FULL_LOG) 2>&1 || { tail -60 $(FULL_LOG); exit 1; }
	@grep -oE 'oracle:.*' $(FULL_LOG)

LIVE := $(ROOT)/research/devfacts/schedule
live-schedule:
	$(CARGO) build -q --release -p devfacts
	cd $(LIVE) && npm ci --silent --no-audit --no-fund && LIVE_SEED=$(ORACLE_SEED) node live.js $(abspath $(ROOT))/target/release/devfacts 3000
	$(LIVE)/live-k8s.sh $(ORACLE_SEED) 20000

DFLIVE := $(abspath $(ROOT)/target/devfacts-datefmt-live)
DFLIVE_LOG := $(ROOT)/target/devfacts-datefmt-live.log
datefmt-live:
	@for t in java javac node npm ruby php gcc curl; do command -v $$t >/dev/null || { echo "devfacts: datefmt-live needs $$t on PATH"; exit 1; }; done
	rm -rf $(DFLIVE) && mkdir -p $(DFLIVE)
	python3 -I $(ROOT)/research/devfacts/datefmt/gen_live.py --seed $(ORACLE_SEED) $(ROOT)/crates/datefmt/tests/data $(DFLIVE)
	$(ROOT)/research/datefmt/record.sh $(DFLIVE) > $(DFLIVE_LOG) 2>&1 || { tail -30 $(DFLIVE_LOG); exit 1; }
	DEVFACTS_DATEFMT_DATA=$(DFLIVE) $(CARGO) test -q --release -p devfacts --test date_format_corpus -- --nocapture >> $(DFLIVE_LOG) 2>&1 || { tail -60 $(DFLIVE_LOG); exit 1; }
	@grep -oE '(datefmt record|oracle):.*' $(DFLIVE_LOG)

DKLIVE := $(abspath $(ROOT)/target/devfacts-dockerignore-live.txt)
DKLIVE_LOG := $(ROOT)/target/devfacts-dockerignore-live.log
dockerignore-live:
	@command -v go >/dev/null || { echo 'devfacts: dockerignore-live needs go on PATH'; exit 1; }
	python3 -I $(ROOT)/research/devfacts/glob/gen_dockerignore.py --seed $(ORACLE_SEED) --groups 800 $(DKLIVE)
	DEVFACTS_DOCKERIGNORE_DATA=$(DKLIVE) $(CARGO) test -q --release -p devfacts --test glob_match_oracle dockerignore -- --nocapture > $(DKLIVE_LOG) 2>&1 || { tail -60 $(DKLIVE_LOG); exit 1; }
	@grep -oE 'oracle:.*' $(DKLIVE_LOG)

CSPLIVE := $(abspath $(ROOT)/target/devfacts-csp-live)
CSPLIVE_LOG := $(ROOT)/target/devfacts-csp-live.log
CSPREC := $(ROOT)/research/devfacts/csp
csp-live:
	@for t in node npm; do command -v $$t >/dev/null || { echo "devfacts: csp-live needs $$t on PATH"; exit 1; }; done
	rm -rf $(CSPLIVE) && mkdir -p $(CSPLIVE)
	cd $(CSPREC) && npm ci --silent --no-audit --no-fund
	cd $(CSPREC) && { node -e 'require("fs").accessSync(require("playwright").chromium.executablePath())' 2>/dev/null || node node_modules/playwright/cli.js install chromium; }
	cd $(CSPREC) && node console.js ../../../crates/cspguard/tests/data/cases.jsonl $(CSPLIVE)/csp_console.jsonl \
	  && node console.js ../../../crates/devfacts/tests/data/csp_extra.jsonl $(CSPLIVE)/csp_extra_chromium.jsonl \
	  && node console.js ../../../crates/devfacts/tests/data/csp_fixed.jsonl $(CSPLIVE)/csp_fixed_chromium.jsonl
	DEVFACTS_CSP_RECORDS=$(CSPLIVE) $(CARGO) test -q --release -p devfacts --test csp_oracle -- --nocapture > $(CSPLIVE_LOG) 2>&1 || { tail -60 $(CSPLIVE_LOG); exit 1; }
	@grep -oE 'oracle:.*' $(CSPLIVE_LOG)
