# THR_2^5 (k-th largest of 5, k = 2) min/max program with 10 ops, found by SAT exact synthesis
# (research/medianet/exact/maj_cnf.py); checked on all 2^5 0-1 inputs
medianet 1
thr2of5-exact10
n 5
live 10
min 5 0 1
max 6 0 1
min 7 2 3
max 8 2 3
min 9 4 6
max 10 4 6
max 11 5 7
min 12 8 10
max 13 11 12
max 14 9 13
out 14
