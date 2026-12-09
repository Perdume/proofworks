#!/usr/bin/env python3
"""decode.py OUT.cnf.map SOLVER_OUTPUT -> code file (one codeword per line, symbols separated by spaces).
The map (written by sym_cnf.py) has one line per word: its symbols, then its orbit variable."""
import sys
true = set()
for l in open(sys.argv[2]):
    if l.startswith('v'):
        true |= {int(x) for x in l.split()[1:] if int(x) > 0}
for l in open(sys.argv[1]):
    *w, o = l.split()
    if int(o) in true:
        print(' '.join(w))
