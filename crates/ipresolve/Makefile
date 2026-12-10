# ipresolve gates (candidates/CANDIDATES-9.md §4). Run from the repository root as
# `make verify.ipresolve`, or here as `make verify`.
#
# verify (quick, no network; ~40 s on 4 vCPU from a cold build; x86_64 or
# aarch64 Linux with glibc, plus Rust's 64- and 32-bit musl targets for the
# musl parts, each skipped with a notice when its target is not installed):
#   hygiene   no_std, forbid(unsafe_code), no `unsafe` in src/
#             (zero external dependencies is checked by the root Makefile)
#   wasm      the library builds for wasm32-unknown-unknown without std
#   oracles   research/ipresolve/oracle.rs built three times: against this
#             host's glibc and against the musl libc.a shipped with Rust's
#             64-bit and 32-bit musl targets
#   test      cargo test --release:
#             - live: model vs the real glibc, musl and musl32 on every string of
#               length <= 6 over a 13-symbol IPv4 alphabet (5.2 M) and of
#               length <= 7 over a 7-symbol IPv6 alphabet (0.96 M), plus 400 k
#               structured random strings; 10 API columns each (inet_aton,
#               __inet_aton_exact, inet_pton x2, getaddrinfo NUMERICHOST with
#               AF_UNSPEC / AF_INET / AF_INET6 / AF_INET6+V4MAPPED,
#               digits_dots x2); 0 mismatches required
#             - corpus: 339 curated strings x 10 columns vs the recorded glibc
#               2.39, musl 1.2 and 32-bit musl labels (runs without oracles);
#               check() blocks every non-public dial in it
#             - dword: every 4099th 32-bit value + edge ranges, as decimal,
#               octal, hex and dotted, three models, read back exactly
#             - bypass: 111 SSRF payloads blocked, public hosts allowed,
#               Rust std parser-vs-connect gap reproduced
#             - class: IANA registry spot checks, 2 M random addresses agree
#               with std::net predicates
#             - cli: table, JSON, stdin, exit codes
#
# verify-full (installs the musl targets with rustup if missing):
#   verify, then
#   full      IPRESOLVE_FULL=1: live alphabets one symbol longer (73 M IPv4 +
#             6.7 M IPv6 strings per library), 4 M structured strings, all
#             2^32 values x 4 forms x 3 models, all a.b short forms
#   corpus    re-record the corpus labels from both libraries; byte-identical
#   dword     the real glibc, musl and 32-bit musl inet_aton on all 2^32
#             values x decimal/octal/hex (12.9 G calls each) against arithmetic

SHELL := /bin/bash
CARGO ?= cargo
PY ?= python3
ROOT := ../..
R := $(ROOT)/research/ipresolve
OUT := $(ROOT)/target/ipresolve-oracle
LOG := $(ROOT)/target/ipresolve-test.log
HOST := $(shell rustc -vV | sed -n 's/^host: //p')
MUSL := $(subst -gnu,-musl,$(HOST))
MUSL32 := $(if $(findstring x86_64,$(HOST)),i686-unknown-linux-musl,armv7-unknown-linux-musleabihf)
NPROC := $(shell nproc 2>/dev/null || echo 4)

.PHONY: verify verify-full hygiene wasm oracles test full corpus dword

verify: hygiene wasm oracles test
	@echo "ipresolve: all quick gates passed"

hygiene:
	@grep -qx '#!\[no_std\]' src/lib.rs || { echo 'ipresolve: src/lib.rs is not #![no_std]'; exit 1; }
	@grep -qx '#!\[forbid(unsafe_code)\]' src/lib.rs || { echo 'ipresolve: missing #![forbid(unsafe_code)]'; exit 1; }
	@! grep -rnw unsafe src --include=*.rs | grep -v 'forbid(unsafe_code)' || { echo 'ipresolve: unsafe in src/'; exit 1; }
	@echo 'ipresolve: no_std, forbid(unsafe_code), no unsafe blocks'

wasm:
	$(CARGO) build -q -p ipresolve --lib --no-default-features --target wasm32-unknown-unknown
	@echo 'ipresolve: wasm32-unknown-unknown no_std build ok'

oracles:
	@mkdir -p $(OUT)
	@case "$(HOST)" in *-linux-gnu) ;; *) echo "ipresolve: the live oracles need a Linux glibc host (this is $(HOST))"; exit 1;; esac
	rustc -O --edition 2021 --target $(HOST) -o $(OUT)/oracle-glibc $(R)/oracle.rs
	@if rustup target list --installed 2>/dev/null | grep -qx '$(MUSL)'; then \
	  rustc -O --edition 2021 --target $(MUSL) -o $(OUT)/oracle-musl $(R)/oracle.rs; \
	else \
	  rm -f $(OUT)/oracle-musl; \
	  echo "ipresolve: $(MUSL) not installed, musl live differential skipped (rustup target add $(MUSL))"; \
	fi
	@rm -f $(OUT)/oracle-musl32
	@if rustup target list --installed 2>/dev/null | grep -qx '$(MUSL32)'; then \
	  rustc -O --edition 2021 --target $(MUSL32) -o $(OUT)/oracle-musl32 $(R)/oracle.rs \
	    && { $(OUT)/oracle-musl32 < /dev/null || { rm -f $(OUT)/oracle-musl32; echo "ipresolve: this host cannot run $(MUSL32) binaries, musl32 live differential skipped"; }; }; \
	else \
	  echo "ipresolve: $(MUSL32) not installed, musl32 live differential skipped (rustup target add $(MUSL32))"; \
	fi

test: oracles
	@mkdir -p $(ROOT)/target
	IPRESOLVE_ORACLE_GLIBC=$(abspath $(OUT))/oracle-glibc \
	IPRESOLVE_ORACLE_MUSL=$$([ -x $(OUT)/oracle-musl ] && echo $(abspath $(OUT))/oracle-musl) \
	IPRESOLVE_ORACLE_MUSL32=$$([ -x $(OUT)/oracle-musl32 ] && echo $(abspath $(OUT))/oracle-musl32) \
	  $(CARGO) test -q --release -p ipresolve -- --nocapture > $(LOG) 2>&1 || { tail -60 $(LOG); exit 1; }
	@grep -oE '(live|corpus|dword|short forms|bypass|std gap|class)[a-z0-9 -]*:.*' $(LOG)
	@grep -q 'live glibc exhaustive-v4: all' $(LOG) || { echo 'ipresolve: glibc live differential did not run'; exit 1; }
	@grep -E '^test result' $(LOG) | awk '{p+=$$4; f+=$$6} END {print "ipresolve: " p " tests passed, " f " failed"}'

full: oracles
	IPRESOLVE_FULL=1 IPRESOLVE_ORACLE_GLIBC=$(abspath $(OUT))/oracle-glibc IPRESOLVE_ORACLE_MUSL=$(abspath $(OUT))/oracle-musl \
	IPRESOLVE_ORACLE_MUSL32=$(abspath $(OUT))/oracle-musl32 \
	  $(CARGO) test -q --release -p ipresolve --test live --test dword -- --nocapture > $(ROOT)/target/ipresolve-full.log 2>&1 \
	  || { tail -40 $(ROOT)/target/ipresolve-full.log; exit 1; }
	@grep -oE '(live|dword|short forms)[a-z0-9 -]*:.*' $(ROOT)/target/ipresolve-full.log
	@! grep -q 'skipped' $(ROOT)/target/ipresolve-full.log || { echo 'ipresolve: a live differential was skipped'; exit 1; }
	@! grep -qE 'test result: FAILED' $(ROOT)/target/ipresolve-full.log

corpus: oracles
	$(PY) $(R)/corpus.py $(OUT)/oracle-glibc $(OUT)/oracle-musl $(OUT)/oracle-musl32 tests/corpus --check

dword: oracles
	set -o pipefail; $(OUT)/oracle-glibc dword 1 $(NPROC) | sed 's/^/glibc inet_aton /'
	set -o pipefail; $(OUT)/oracle-musl dword 1 $(NPROC) | sed 's/^/musl inet_aton /'
	set -o pipefail; $(OUT)/oracle-musl32 dword 1 $(NPROC) | sed 's/^/musl32 inet_aton /'
	@echo 'ipresolve: real glibc, musl and 32-bit musl read all 2^32 values x decimal/octal/hex exactly as arithmetic says (matches the model by the dword test)'

verify-full:
	@rustup target list --installed | grep -qx '$(MUSL)' || rustup target add $(MUSL)
	@rustup target list --installed | grep -qx '$(MUSL32)' || rustup target add $(MUSL32)
	@$(MAKE) --no-print-directory verify
	@$(MAKE) --no-print-directory full corpus dword
	@echo "ipresolve: all full gates passed"
