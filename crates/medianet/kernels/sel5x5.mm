# Median of 5 sorted columns of height 5 (column-major, each column ascending).
# tableau.py: rank-row sorts (5 x sort5) leave 13 candidates whose rank bounds allow
# them to be the median; Dobbelaere median-13 network on them, care-pruned (live 98).
# resynth.py: SAT window resynthesis with observability don't-cares, seed 61,
# windows up to 10 ops (live 98 -> 86). Verified on all 6^5 sorted-column states.
medianet 1
name sel5x5
n 25
pre cols 5 5
spec median
live 86
min 25 0 15
max 26 0 15
min 27 5 20
max 28 27 26
max 29 5 20
max 30 10 29
min 31 10 29
max 32 28 30
min 33 28 30
max 34 31 33
max 35 25 34
max 36 6 21
max 37 1 11
min 38 6 21
min 39 1 11
max 40 38 39
max 41 16 40
min 42 16 40
min 43 37 36
max 44 37 36
max 45 42 43
min 46 41 44
max 47 41 44
min 48 45 46
max 49 45 46
min 50 2 17
max 51 2 17
min 52 7 22
max 53 7 22
min 54 50 12
max 55 50 12
min 56 52 51
max 57 52 51
max 58 54 56
min 59 55 53
max 60 55 53
min 61 58 59
max 62 58 59
min 63 57 60
min 64 62 63
min 65 3 18
max 66 3 18
min 67 8 23
max 68 8 23
min 69 65 13
max 70 65 13
min 71 67 66
max 72 67 66
min 73 69 71
max 74 69 71
min 75 70 68
min 76 74 75
max 77 74 75
min 78 4 19
max 79 4 19
min 80 9 24
max 81 9 24
min 82 78 14
max 83 78 14
min 84 80 79
min 85 82 84
max 86 82 84
min 87 83 81
min 88 86 87
max 89 61 48
max 90 35 73
min 91 32 85
min 92 49 76
max 93 49 76
min 94 47 88
min 95 64 90
max 96 64 90
min 97 94 96
max 98 63 62
max 99 32 85
min 100 77 99
min 101 72 100
max 102 95 92
max 103 89 102
max 104 91 103
min 105 101 98
min 106 104 97
max 107 104 97
min 108 105 93
max 109 106 108
min 110 109 107
out 110
