# Median network on 25 inputs: 85 CE, depth 16, cost 146.
# Source: https://bertdobbelaere.github.io/median_networks.html (page of Sun Dec  6 15:10:44 2026).
# Same network as OpenCV 4.x median_blur.simd.hpp 5x5 ("146 min/max").
medianet 1
name median25-dobbelaere
n 25
pre none
spec median
live 146
cx 0 1
cx 2 3
cx 4 5
cx 6 7
cx 8 9
cx 10 11
cx 12 13
cx 14 15
cx 16 17
cx 18 19
cx 20 21
cx 22 23
cx 0 2
cx 1 3
cx 4 6
cx 5 7
cx 8 10
cx 9 11
cx 12 14
cx 13 15
cx 16 18
cx 17 19
cx 20 22
cx 21 23
cx 0 4
cx 1 5
cx 2 6
cx 3 7
cx 8 12
cx 9 13
cx 10 14
cx 11 15
cx 16 20
cx 17 21
cx 18 22
cx 19 23
cx 0 8
cx 1 9
cx 2 10
cx 3 11
cx 4 12
cx 5 13
cx 6 14
cx 7 15
cx 3 19
cx 5 21
cx 6 22
cx 7 23
cx 8 16
cx 9 17
cx 10 18
cx 12 20
cx 1 12
cx 2 9
cx 3 5
cx 4 10
cx 11 21
cx 13 22
cx 14 19
cx 18 20
cx 9 10
cx 11 13
cx 7 13
cx 10 12
cx 11 14
cx 5 11
cx 10 16
cx 12 18
cx 3 12
cx 9 16
cx 11 20
cx 14 18
cx 5 16
cx 6 12
cx 7 14
cx 11 17
cx 7 16
cx 11 24
cx 12 17
cx 7 11
cx 16 24
cx 6 11
cx 12 16
cx 11 12
cx 12 16
out 12
