# mcpserve gate. Run from the repository root as `make verify.mcpserve`, or here
# as `make verify`.
#
# verify (quick, no network; ~20 s):
#   hygiene   forbid(unsafe_code), no `unsafe` in src/
#   test      cargo test --release (unit, doc, integration; also builds examples/demo):
#             - documented: the schema-subset table (every keyword, accept and reject)
#               and the keyword whitelist (anything else is a schema error).
#             - scenario: in-memory conversations: modern discover -> list -> call,
#               legacy initialize -> initialized -> list -> call for all 4 legacy
#               revisions, unsupported version (-32022), JSON-RPC error table, depth
#               bomb, notifications, batches, input-schema violations -> isError,
#               panic isolation, output-schema guard, serve() over buffers.
#             - spec (oracle): every response validated against the official MCP
#               schema.json of its revision (2024-11-05 .. 2026-07-28) in strict mode
#               (no member the revision does not define), and the official 2026-07-28
#               example requests answered with the official example responses
#               (tests/spec/, written by research/mcpserve/fetch_spec.py).
#             - stdio: the demo server as a real process: stdout carries only MCP
#               messages, a panic goes to stderr and serving continues, EOF -> exit 0.
#
# No wasm32 step: this crate is std-only by design (stdio streams, catch_unwind
# panic isolation); a wasm32-unknown-unknown build has neither, so it would prove
# nothing about the code that runs.
#
# verify-full = verify + spec-drift + interop (both need network):
#   spec-drift  re-fetch the official schemas and examples at the pinned commit into a
#               temporary directory and compare byte for byte with tests/spec/
#               (exit 1 = DRIFT, exit 2 = could not fetch: UNVERIFIED).
#   interop     drive examples/demo with the official MCP TypeScript SDK clients:
#               @modelcontextprotocol/sdk 1.32.2 (2025-11-25 initialize handshake) and
#               @modelcontextprotocol/client 2.5.0 (2026-07-28 pinned, auto negotiation,
#               default legacy mode); versions locked in interop/package-lock.json.
#               Needs node >= 20 and npm (exit 2 = UNVERIFIED when missing).

SHELL := /bin/bash
CARGO ?= cargo
ROOT := ../..

.PHONY: verify verify-full hygiene test spec-drift interop

verify: hygiene test

hygiene:
	@grep -qx '#!\[forbid(unsafe_code)\]' src/lib.rs || { echo 'mcpserve: missing #![forbid(unsafe_code)]'; exit 1; }
	@! grep -rnw unsafe src --include=*.rs || { echo 'mcpserve: unsafe in src/'; exit 1; }
	@echo 'mcpserve: forbid(unsafe_code), no unsafe blocks, std only'

LOG := $(ROOT)/target/mcpserve-test.log
test:
	@mkdir -p $(ROOT)/target
	$(CARGO) test -q --release -p mcpserve -- --nocapture > $(LOG) 2>&1 || { tail -80 $(LOG); exit 1; }
	@grep -oE '(documented|scenario|spec|stdio): .*' $(LOG)
	@grep -E '^test result:' $(LOG) | awk '{p+=$$4; f+=$$6} END {print "mcpserve: " p " tests passed, " f " failed"}'

verify-full: verify spec-drift interop

spec-drift:
	@python3 -I $(ROOT)/research/mcpserve/fetch_spec.py --check tests/spec | grep -v '^schema-\|^examples:'; exit $${PIPESTATUS[0]}

interop:
	@command -v node >/dev/null && command -v npm >/dev/null || { echo 'mcpserve interop: UNVERIFIED (node/npm not found)'; exit 2; }
	$(CARGO) build -q --release -p mcpserve --example demo
	@cd interop && npm ci --no-audit --no-fund --loglevel=error >/dev/null
	@cd interop && node run.mjs ../$(ROOT)/target/release/examples/demo
