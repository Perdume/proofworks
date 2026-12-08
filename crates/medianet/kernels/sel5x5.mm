# Median of 5 sorted columns of height 5 (column-major, each column ascending).
# careprune.py: Dobbelaere median network (85 CE, cost 146) with every
# comparator that never swaps on column-sorted inputs removed; window-to-wire assignment
# hill-climbed for 120s, seed 1.
medianet 1
name sel5x5-careprune
n 25
pre cols 5 5
spec median
live 100
cx 22 10
cx 5 4
cx 22 5
cx 10 4
cx 6 11
cx 7 12
cx 13 8
cx 14 9
max 22 0 22
cx 1 10
cx 2 5
cx 15 20
cx 17 21
cx 16 23
cx 18 24
cx 1 7
cx 3 12
cx 22 13
cx 10 14
cx 5 8
min 4 4 9
cx 3 18
cx 10 21
cx 5 23
min 4 4 24
max 15 6 15
cx 7 17
cx 11 16
cx 13 20
max 13 1 13
max 7 2 7
cx 3 10
max 11 22 11
min 12 12 21
min 14 14 23
min 8 8 18
cx 16 20
cx 7 11
cx 12 14
min 4 4 14
cx 11 13
cx 12 8
cx 10 12
max 15 11 15
cx 13 16
max 13 3 13
max 15 7 15
min 12 12 20
min 8 8 16
max 15 10 15
cx 5 13
min 4 4 8
cx 12 17
cx 4 15
cx 12 19
min 13 13 17
max 12 4 12
min 15 15 19
max 12 5 12
cx 13 15
max 13 12 13
min 13 13 15
out 13
