# Lean gate (run from lean/; the root `make lean` calls this).
#
#   make verify   build every default lean_lib with warnings as errors, so a `sorry`
#                 or an unused-variable slip fails the gate. Each lib pins the axioms of its
#                 headline theorems with `#guard_msgs in #print axioms` (lean/README.md).
LAKE ?= lake

.PHONY: verify deps sortnet-networks

# No package dependencies: the manifest must list none.
deps:
	@python3 -c 'import json,sys; p=json.load(open("lake-manifest.json"))["packages"]; sys.exit("lean: lake-manifest.json lists dependencies: %s" % [x.get("name") for x in p]) if p else print("lean deps: none")'

# Sortnet: lean/Sortnet/Networks.lean must equal the networks crates/sortnet ships.
sortnet-networks:
	@python3 scripts/sortnet_networks.py --check

verify: deps sortnet-networks
	@command -v $(LAKE) >/dev/null || { echo 'lean: lake not found (install elan: https://github.com/leanprover/elan; the toolchain comes from lean/lean-toolchain)'; exit 1; }
	$(LAKE) build --wfail
