# MAJ_5 / median-of-5 min/max program with 10 ops, found by SAT exact synthesis
# (research/medianet/exact/maj_cnf.py); checked on all 2^5 0-1 inputs
# Optimal: no program with 9 or fewer min/max ops computes the median of 5
# (research/medianet/exact/certs/MAJ5_lb10.cert, DRAT proofs checked by drat-trim).
medianet 1
name median5-exact
n 5
pre none
spec median
live 10
min 5 0 1
max 6 0 1
min 7 2 3
max 8 2 3
max 9 5 7
min 10 4 9
max 11 4 9
min 12 8 11
min 13 6 12
max 14 10 13
out 14
