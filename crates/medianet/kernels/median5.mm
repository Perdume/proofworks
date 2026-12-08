# Median network on 5 inputs: 7 CE, depth 5, cost 10.
# Source: https://bertdobbelaere.github.io/median_networks.html (page of Sun Dec  6 15:10:44 2026).
medianet 1
name median5-dobbelaere
n 5
pre none
spec median
live 10
cx 0 1
cx 2 3
cx 0 2
cx 1 3
cx 2 4
cx 1 2
cx 2 4
out 2
