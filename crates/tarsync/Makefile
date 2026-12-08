# tarsync quick gate (stub; the real gate lands with the core PR).
CARGO ?= cargo
.PHONY: verify verify-full
verify:
	$(CARGO) test -q -p tarsync
	$(CARGO) build -q -p tarsync --no-default-features --target wasm32-unknown-unknown
verify-full: verify
