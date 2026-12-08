# Median of 3 sorted columns of height 3 (column-major, each column ascending):
# med3(max of column minima, med3 of column medians, min of column maxima).
# Classic construction (e.g. Smith, Xilinx Xcell 23, 1996).
medianet 1
name sel3x3-classic
n 9
pre cols 3 3
spec median
live 12
max 9 0 3
max 10 9 6
min 11 2 5
min 12 11 8
min 13 1 4
max 14 1 4
min 15 14 7
max 16 13 15
min 17 10 16
max 18 10 16
min 19 18 12
max 20 17 19
out 20
