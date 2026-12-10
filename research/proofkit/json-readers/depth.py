#!/usr/bin/env python3
"""How deep an array may nest before Python's json.loads refuses it.

    python3 research/proofkit/json-readers/depth.py
"""
import json
import sys


def reads(levels):
    try:
        json.loads('[' * levels + ']' * levels)
        return True
    except RecursionError:
        return False


low, high = 1, 200000
while low < high:
    middle = (low + high + 1) // 2
    if reads(middle):
        low = middle
    else:
        high = middle - 1
print(f'python {sys.version.split()[0]} json.loads: reads {low} levels, refuses {low + 1} (RecursionError; sys.getrecursionlimit() is {sys.getrecursionlimit()})')
