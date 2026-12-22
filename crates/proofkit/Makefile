# proofkit gate. Run from the repository root as `make verify.proofkit`, or
# here as `make verify`.
#
# verify (quick, no network; under a minute):
#   hygiene   forbid(unsafe_code) in the library and the binary, no `unsafe`
#             in src/. The root gate (scripts/hygiene.sh, bundle rule) checks
#             that every dependency is a crate of this workspace.
#   wasm      the library builds for wasm32-unknown-unknown (the playground
#             and other embedders use it without the command line)
#   test      cargo test --release:
#             - oracle: on tens of thousands of generated inputs every verdict
#               equals the judgement of the engine behind it, and on generated
#               files every finding of `scan` is the engine's, same rule and
#               same line (the adapter adds wording, never judgement). The
#               reader of git's index lists what `git ls-files` lists for
#               index files that git wrote (tests/data/git-index, recorded by
#               research/proofkit/git-index.sh). Who accepts a JSON document
#               (all, Python alone, all but Go, none) is what CPython, Go and
#               Node did on 4,000 documents (tests/data/json-accept.tsv,
#               recorded by research/proofkit/json-readers/accept.py). `sh
#               quote` quotes exactly the bare words that dash, bash, zsh,
#               ksh93, mksh, busybox sh or yash read as something else, of
#               9,729 tried in each (tests/data/sh-bare-words.tsv, recorded
#               by research/proofkit/sh-bare-words/record.py), and `sh split`
#               finds the commands and words they find on 2,848 lines
#               (tests/data/sh-split.tsv, by research/proofkit/sh-split).
#             - robustness: hostile bytes never panic a check or a scan; every
#               report is printable (no control or direction-override
#               characters) and valid JSON or SARIF; every canonical form
#               offered is itself consistent and its own canonical form; files
#               and values built to exhaust a parser end in a report on a 1 MiB
#               stack (what an engine does not read is "not checked"), and
#               an email address of repeated characters at the 1,024-byte
#               limit on a 512 KiB stack; a
#               value marked in a generated file never reaches a finding; a
#               damaged git index is never taken for a whole one; every call
#               of an MCP tool, whatever its arguments, is answered with a
#               result inside the tool's schema.
#             - documented: codecs round-trip and hit known answers; the
#               command line keeps its exit statuses, JSON shape and messages
#               (tests/cli.rs, tests/scan.rs); the MCP server holds a
#               conversation in both generations of the protocol, and its
#               scan_files reads nothing outside the root (tests/mcp.rs);
#               every console example in README.md reproduces byte for byte;
#               every developer tool runs as `proofkit <tool>` with its own
#               arguments, input and exit status, and its help, version and
#               usage errors name `proofkit <tool>` (tests/tools.rs).
#
# verify-full is the same gate: the engines' own verify-full targets re-derive
# their oracles from the real parsers.

SHELL := /bin/bash
CARGO ?= cargo
ROOT := ../..

.PHONY: verify verify-full hygiene wasm test

verify: hygiene wasm test

hygiene:
	@grep -qx '#!\[forbid(unsafe_code)\]' src/lib.rs || { echo 'proofkit: src/lib.rs is missing #![forbid(unsafe_code)]'; exit 1; }
	@grep -qx '#!\[forbid(unsafe_code)\]' src/main.rs || { echo 'proofkit: src/main.rs is missing #![forbid(unsafe_code)]'; exit 1; }
	@! grep -rnE '\bunsafe[[:space:]]*(\{|fn\b|impl\b|trait\b|extern\b)' src --include=*.rs || { echo 'proofkit: unsafe in src/'; exit 1; }
	@echo 'proofkit: forbid(unsafe_code), no unsafe blocks'

wasm:
	$(CARGO) build -q -p proofkit --lib --target wasm32-unknown-unknown
	@echo 'proofkit: library builds for wasm32-unknown-unknown'

LOG := $(ROOT)/target/proofkit-test.log
test:
	@mkdir -p $(ROOT)/target
	$(CARGO) test -q --release -p proofkit -- --nocapture > $(LOG) 2>&1 || { tail -60 $(LOG); exit 1; }
	@grep -oE '(oracle|robustness|documented):.*' $(LOG)

verify-full: verify
