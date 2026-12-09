# ramsey gates. Run from the repository root as `make verify.ramsey`, or here as `make verify`.
#
# verify (quick, no network, about 40 s on 4 vCPU):
#   audit      forbid(unsafe_code), no `unsafe` in src/
#   wasm       the library builds for wasm32-unknown-unknown
#   test       cargo test: graph6, cliques, extension search vs brute force, RUP refutations,
#              DRAT checker (RUP, RAT, deletions, both proof formats), canonical labelling,
#              k-swap vs brute force, CNF generator, sequential counter, lex/symmetry breaking
#   known      the 328 graphs of data/r55_42some.g6 (+ complements = 656) are (5,5,42)-graphs,
#              pairwise non-isomorphic, with |Aut| = 1 for 212 and 2 for 116 (McKay-Radziszowski)
#   extend     none of the 656 has a one-vertex extension to a (5,5,43)-graph; each refutation
#              is a RUP proof checked by the DRAT checker
#   swap1      deleting any vertex of any of them and re-adding a vertex in every possible way
#              gives no new (5,5,42)-graph and no (5,5,43)-graph
#   certs      every DRAT certificate in certs/sym/MANIFEST: the formula is rebuilt from its
#              parameters and the proof is checked (no CNF file is trusted)
#   negative   the checker rejects a valid proof against a satisfiable formula, and a truncated one
#   cubes      cube-and-conquer: a small certificate (certs/cubes/*.cubes.xz) passes `cube-check`,
#              the same with a cube left out or with a section emptied is rejected, and the cubes
#              of every recorded recipe (certs/cubes/*.tree) form a complete decision tree
#
# verify-full: verify + the 2-swap neighbourhood (about 40 s) and the 3-swap neighbourhood
# (about 11 min on 4 vCPU), compared with research/ramsey/RESULTS.md.
#
# cubes-rebuild (not part of either gate; needs python-sat): re-solve every leaf of every
# recipe with its recorded seed (CaDiCaL is deterministic, so the proofs come back byte for
# byte) in $(ROOT)/target/cubes/, then check the certificate with `cube-check`. 3:10 takes
# about 15 CPU-minutes to rebuild and 20 to check, 3:11 about 80 and 95; the proofs need
# 1 GB and 9 GB of disk.
SHELL := /bin/bash
CARGO ?= cargo
ROOT := ../..
BIN := $(ROOT)/target/release/ramsey
DATA := data/r55_42some.g6

.PHONY: verify verify-full audit wasm build test known extend swap1 certs certs-full negative cubes cubes-rebuild swap2 swap3

verify: audit wasm test known extend swap1 certs negative cubes

audit:
	@grep -qx '#!\[forbid(unsafe_code)\]' src/lib.rs || { echo 'ramsey: missing #![forbid(unsafe_code)]'; exit 1; }
	@! grep -rnw unsafe src --include=*.rs | grep -v 'forbid(unsafe_code)' || { echo 'ramsey: unsafe in src/'; exit 1; }
	@echo 'ramsey: forbid(unsafe_code), no unsafe blocks'

wasm:
	$(CARGO) build -q -p ramsey --lib --target wasm32-unknown-unknown
	@echo 'ramsey: wasm32-unknown-unknown build ok'

build:
	$(CARGO) build -q --release -p ramsey

test:
	$(CARGO) test -q --release -p ramsey

known: build
	@out=$$($(BIN) check 5 5 $(DATA)); echo "$$out"; \
	  grep -q '328 graphs, orders {42: 328}, edges 423..=430, degrees 19..=22: 328 are (5,5)-graphs, 0 are not' <<<"$$out"
	@aut=$$($(BIN) canon $(DATA) --aut); \
	  distinct=$$(awk '{print $$1}' <<<"$$aut" | sort -u | wc -l); \
	  one=$$(awk '$$2==1' <<<"$$aut" | wc -l); two=$$(awk '$$2==2' <<<"$$aut" | wc -l); \
	  echo "canonical forms: $$distinct distinct; |Aut|=1: $$one, |Aut|=2: $$two"; \
	  test "$$distinct" = 328 -a "$$one" = 212 -a "$$two" = 116
	@both=$$($(BIN) canon $(DATA) --complements | sort -u | wc -l); echo "with complements: $$both distinct"; test "$$both" = 656

extend: build
	@out=$$($(BIN) extend 5 5 $(DATA) --complements --certify); echo "$$out"; \
	  grep -q '^656 graphs: 656 have no one-vertex extension, 0 extensions in total' <<<"$$out" && \
	  grep -q '^refutations: 656 checked by the DRAT checker' <<<"$$out"

swap1: build
	@out=$$($(BIN) swap 1 5 5 $(DATA) 2>/dev/null); echo "$$out"; \
	  grep -q '^known set: 656 graphs' <<<"$$out" && \
	  grep -q '13776 subgraphs on 41 vertices' <<<"$$out" && \
	  grep -q 'new graphs outside the known set: 0$$' <<<"$$out" && \
	  grep -q '^extensions by 2 vertices (order 43): 0$$' <<<"$$out"

TIERS ?= quick
certs: build
	@n=0; while read -r nn s t p k file tier opts; do \
	  case "$$nn" in ''|\#*) continue;; esac; \
	  case " $(TIERS) " in *" $$tier "*) ;; *) continue;; esac; \
	  out=$$(xz -dc certs/sym/$$file | $(BIN) sym-check $$nn $$s $$t $$p $$k - $$opts | tail -1); \
	  echo "  n=$$nn p=$$p k=$$k $$opts: $$out"; \
	  case "$$out" in VERIFIED*) n=$$((n+1));; *) exit 1;; esac; \
	done < certs/sym/MANIFEST; echo "certs: $$n DRAT certificates verified"

negative: build
	@out=$$(xz -dc certs/sym/n43_p43_k1.drat.xz | $(BIN) sym-check 41 5 5 41 1 - | tail -1); echo "  43-vertex circulant proof vs the satisfiable 41-vertex circulant formula: $$out"; \
	  case "$$out" in REJECTED*) ;; *) exit 1;; esac
	@out=$$(xz -dc certs/sym/n43_p43_k1.drat.xz | grep -v '^0$$' | $(BIN) sym-check 43 5 5 43 1 - | tail -1); echo "  same proof without its empty clause: $$out"; \
	  case "$$out" in REJECTED*) ;; *) exit 1;; esac

CUBE19 := certs/cubes/n43_p19_k2.cubes.xz
cubes: build
	@out=$$(xz -dc $(CUBE19) | $(BIN) cube-check 43 5 5 19 2 - | tail -1); echo "  19:2 in 4 cubes: $$out"; \
	  case "$$out" in VERIFIED*) ;; *) exit 1;; esac
	@out=$$(xz -dc $(CUBE19) | awk '/^c cube -1 -2 0/{exit} {print}' | $(BIN) cube-check 43 5 5 19 2 - | tail -1); \
	  echo "  same without its last cube: $$out"; case "$$out" in REJECTED*) ;; *) exit 1;; esac
	@out=$$(xz -dc $(CUBE19) | awk '/^c cube -1 -2 0/{print; print "0"; exit} {print}' | $(BIN) cube-check 43 5 5 19 2 - | tail -1); \
	  echo "  same with the last cube's proof replaced by an empty clause: $$out"; case "$$out" in REJECTED*) ;; *) exit 1;; esac
	@for r in certs/cubes/*.tree; do out=$$($(BIN) cube-cover $$r); echo "  $$r: $$out"; \
	  case "$$out" in COMPLETE*) ;; *) exit 1;; esac; done

cubes-rebuild: build
	@for r in certs/cubes/*.tree; do \
	  set -- $$(head -1 $$r); opts=$$(sed 's/.*options //' <<<"$$(head -1 $$r)"); \
	  w=$(ROOT)/target/cubes/$$(basename $$r .tree); mkdir -p $$w; \
	  python3 $(ROOT)/research/ramsey/cube.py rebuild --recipe $$r --dir $$w --out $$w/cert.cubes || exit 1; \
	  out=$$($(BIN) cube-check $$6 $$8 $${10} $${12} $${14} $$w/cert.cubes $$opts | tail -1); \
	  echo "  $$r: $$out"; case "$$out" in VERIFIED*) ;; *) exit 1;; esac; done

swap2: build
	@out=$$($(BIN) swap 2 5 5 $(DATA) 2>/dev/null); echo "$$out"; \
	  grep -q '282408 subgraphs on 40 vertices' <<<"$$out" && \
	  grep -q 'new graphs outside the known set: 0$$' <<<"$$out" && \
	  grep -q '^extensions by 3 vertices (order 43): 0$$' <<<"$$out"

swap3: build
	@out=$$($(BIN) swap 3 5 5 $(DATA) 2>/dev/null); echo "$$out"; \
	  grep -q '3765440 subgraphs on 39 vertices' <<<"$$out" && \
	  grep -q 'new graphs outside the known set: 0$$' <<<"$$out" && \
	  grep -q '^extensions by 4 vertices (order 43): 0$$' <<<"$$out"

certs-full:
	@$(MAKE) --no-print-directory certs TIERS="quick full"

verify-full: verify certs-full swap2 swap3
