#!/usr/bin/env python3
"""What Python's json.loads makes of bytes that are not plain UTF-8 text.

    python3 research/proofkit/json-readers/encoding.py
"""
import json
import sys

CASES = [
    ('a wrong byte inside a string', b'["a\xffb"]'),
    ('a truncated sequence inside a string', b'["a\xe2\x82"]'),
    ('a wrong byte outside a string', b'[1,\xff2]'),
    ('a byte order mark, as bytes', b'\xef\xbb\xbf{"a":1}'),
    ('a byte order mark, as text', '﻿{"a":1}'),
]
for name, document in CASES:
    try:
        print(f'python {sys.version.split()[0]} json.loads: {name}: reads {json.loads(document)!r}')
    except ValueError as error:
        print(f'python {sys.version.split()[0]} json.loads: {name}: refuses ({type(error).__name__})')
