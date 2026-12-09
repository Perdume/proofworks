#!/usr/bin/env python3
"""Simulate test results for a CSV suite with one planted faulty interaction:
a test fails iff it contains every factor=value given.

usage: plant_fault.py SUITE.csv factor=value [factor=value ...]   (results on stdout)
"""
import csv
import sys

rows = list(csv.reader(open(sys.argv[1], newline="")))
head, tests = rows[0], rows[1:]
want = [a.split("=", 1) for a in sys.argv[2:]]
for t in tests:
    d = dict(zip(head, t))
    print("fail" if all(d[f] == v for f, v in want) else "pass")
