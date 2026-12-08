# Median of 5 sorted columns of height 5 (column-major, each column ascending).
# careprune.py: Dobbelaere median network (85 CE, cost 146) with every
# comparator that never swaps on column-sorted inputs removed; window-to-wire assignment
# hill-climbed for 120s, seed 1.
# resynth.py: SAT window resynthesis from sel5x5.mm (live 100 -> 94), seed 5, 200s.
medianet 1
name sel5x5
n 25
pre cols 5 5
spec median
live 94
min 25 22 10
max 26 22 10
min 27 5 4
max 28 5 4
max 29 25 27
min 30 26 28
max 31 26 28
max 32 6 11
min 33 7 12
max 34 7 12
min 35 14 9
max 36 14 9
min 37 1 30
max 38 1 30
min 39 2 29
min 40 17 21
max 41 17 21
min 42 16 23
max 43 16 23
min 44 18 24
max 45 18 24
min 46 37 33
max 47 37 33
min 48 3 34
max 49 3 34
min 50 38 35
max 51 38 35
min 52 31 36
min 53 48 44
min 54 50 41
max 55 50 41
min 56 52 45
min 57 47 40
max 58 47 40
max 59 32 42
min 60 13 8
max 61 15 46
max 62 20 61
max 63 0 62
max 64 60 63
min 65 60 63
min 66 53 54
max 67 53 54
min 68 49 55
max 69 13 8
max 70 2 29
max 71 48 44
min 72 43 69
max 73 70 72
min 74 51 73
min 75 70 72
min 76 59 64
max 77 59 64
min 78 68 74
max 79 68 74
min 80 56 79
min 81 0 62
max 82 42 39
max 83 57 65
min 84 32 82
max 85 81 84
max 86 83 85
min 87 78 71
max 88 78 71
min 89 67 87
max 90 67 87
min 91 86 76
max 92 86 76
max 93 66 91
min 94 90 77
min 95 88 92
min 96 6 11
min 97 15 20
min 98 83 85
max 99 89 97
max 100 96 98
max 101 99 100
min 102 75 93
max 103 75 93
min 104 80 95
min 105 94 58
max 106 94 58
min 107 104 101
max 108 104 101
min 109 105 19
max 110 105 19
min 111 103 106
max 112 107 109
min 113 108 110
max 114 102 112
min 115 111 113
max 116 111 113
max 117 114 115
min 118 117 116
out 118
