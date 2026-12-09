# research/pvsnp quick and full gates.
#
#   make verify        about 3 minutes: n=4 exact table re-solved with LRAT proofs
#                      (lrat-check + independent lratcheck.py), must-fail controls,
#                      stored circuits re-evaluated, n=5 certificates spot-checked
#                      (CNF hash + fresh proof), gate-elimination lemma executed on
#                      stored and random circuits, 3.5n potential LP check
#   make verify-full   hours: n=5 table, find + certify (LRAT) from scratch, with
#                      gate-elimination budgets taken from results/sym4.jsonl
#   make cdcl          A2 experiment (PHP and Tseitin scaling), about 10 minutes
#
# Needs: python3, cadical on PATH (Ubuntu: apt install cadical). lrat-check
# from drat-trim is used when present (cc -O2 -o lrat-check lrat-check.c).

PY ?= python3

.PHONY: verify verify-full cdcl
verify:
	@command -v cadical >/dev/null || { echo 'verify: cadical not found (apt install cadical)'; exit 1; }
	$(PY) exact/verify.py
	$(PY) exact/ge_lemma.py
	$(PY) theory/potential_lp.py

verify-full: verify
	cd exact && $(PY) table.py 5 --out /tmp/pvsnp-sym5.jsonl --phase both --ge --refine 2 --refine1 3

cdcl:
	$(PY) experiments/cdcl_scaling.py --limit 120
