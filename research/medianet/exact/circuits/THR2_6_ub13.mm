# THR_2^6 (2nd largest of 6) with 13 min/max ops: per half {a,b,c}: p = max(a,b), q = min(a,b),
# T2 = max(q, min(p,c)), OR = max(p,c); then max(T2L, T2R, min(ORL, ORR)).
n 6
max 6 0 1
min 7 0 1
min 8 6 2
max 9 7 8
max 10 6 2
max 11 3 4
min 12 3 4
min 13 11 5
max 14 12 13
max 15 11 5
min 16 10 15
max 17 9 14
max 18 17 16
out 18
