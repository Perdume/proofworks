# Median of 7 sorted columns of height 7 (column-major, each column ascending).
# careprune.py: Dobbelaere median network (229 CE, cost 410) with every
# comparator that never swaps on column-sorted inputs removed; window-to-wire assignment
# hill-climbed for 1500s, seed 1.
medianet 1
name sel7x7-careprune
n 49
pre cols 7 7
spec median
live 308
cx 0 15
cx 21 13
cx 17 22
cx 18 23
cx 30 35
cx 38 31
cx 33 39
cx 15 4
cx 10 21
cx 14 17
cx 23 20
cx 36 33
cx 40 42
cx 41 44
cx 4 6
cx 7 10
cx 24 28
cx 26 32
cx 25 29
cx 27 34
cx 35 37
cx 42 47
cx 44 48
cx 0 7
cx 15 9
cx 2 8
cx 4 11
cx 1 10
cx 5 12
cx 3 21
cx 6 13
cx 14 24
cx 16 26
cx 17 25
cx 22 27
cx 23 32
cx 19 29
cx 20 34
cx 30 40
cx 35 41
cx 38 42
cx 31 44
cx 36 45
cx 37 46
cx 39 48
cx 15 35
cx 2 38
cx 4 31
cx 1 36
cx 5 37
cx 3 33
cx 6 39
cx 7 40
cx 9 41
cx 8 42
cx 11 44
cx 10 45
cx 12 46
cx 21 47
cx 22 23
cx 25 28
cx 4 17
cx 3 18
cx 6 28
cx 9 16
cx 11 25
cx 10 24
cx 22 40
cx 23 36
cx 20 31
cx 27 41
cx 32 45
cx 29 33
max 3 0 3
max 10 4 10
max 22 1 22
cx 6 26
max 30 9 30
cx 11 38
cx 12 36
min 13 13 33
cx 16 18
cx 17 24
cx 19 40
cx 20 32
cx 27 29
min 28 28 44
min 31 31 45
min 41 41 48
cx 5 19
max 30 3 30
cx 6 8
cx 21 29
min 13 13 41
cx 16 35
cx 17 23
cx 18 20
cx 24 27
cx 26 42
cx 25 32
cx 37 40
max 5 2 5
max 14 6 14
max 17 7 17
cx 8 23
max 16 10 16
cx 21 19
cx 26 35
cx 25 37
min 32 32 39
min 29 29 31
min 34 34 40
min 42 42 46
max 14 15 14
cx 5 18
cx 8 24
max 17 11 17
cx 12 35
cx 21 38
cx 22 26
cx 19 28
cx 20 37
cx 27 42
min 32 32 36
min 34 34 47
max 16 5 16
cx 12 23
cx 21 18
max 22 17 22
cx 25 38
cx 27 35
min 28 28 32
min 29 29 42
cx 12 18
max 14 21 14
cx 16 26
cx 22 24
cx 19 29
cx 20 28
cx 27 38
min 34 34 35
max 22 12 22
min 13 13 29
cx 14 25
max 30 16 30
cx 23 34
min 28 28 38
cx 13 20
max 22 14 22
cx 18 25
cx 23 27
cx 24 30
min 28 28 34
max 18 8 18
cx 13 23
max 24 22 24
min 20 20 28
cx 25 30
min 27 27 37
cx 18 26
cx 23 20
cx 19 27
cx 24 25
max 18 13 18
cx 23 26
cx 19 25
min 27 27 30
max 24 18 24
max 19 23 19
min 20 20 27
min 26 26 25
cx 19 20
cx 24 26
max 24 19 24
min 20 20 26
cx 20 24
min 24 24 43
max 24 20 24
out 24
