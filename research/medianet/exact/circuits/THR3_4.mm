# THR_3^4 (k-th largest of 4, k = 3) min/max program with 7 ops, found by SAT exact synthesis
# (research/medianet/exact/maj_cnf.py); checked on all 2^4 0-1 inputs
medianet 1
thr3of4-exact7
n 4
live 7
min 4 0 1
max 5 0 1
min 6 2 3
max 7 2 3
min 8 5 6
min 9 4 7
max 10 8 9
out 10
