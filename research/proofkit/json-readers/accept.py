#!/usr/bin/env python3
"""Which of three real JSON parsers accept each of 4,000 generated documents.

    python3 research/proofkit/json-readers/accept.py > crates/proofkit/tests/data/json-accept.tsv

It is the oracle for the acceptance half of `proofkit check json` (OK,
DIVERGENT or REJECTED) and of the json rules of `proofkit scan`: which
documents all three read, which only Python reads (NaN, Infinity and
-Infinity where a value stands), and which none reads.

Each line: the document as hex of its UTF-8 bytes, then 1 (accepts) or 0 for
Python's json.loads of the text, Go's json.Unmarshal of the bytes into `any`
(accept.go), and Node's JSON.parse of the text (accept.mjs). The generator is
seeded, so a rerun with the same Python version writes the same documents.
Needs `go` and `node` on the PATH.
"""
import json
import os
import random
import subprocess
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
rng = random.Random(20261209)

LITERALS = ['NaN', 'Infinity', '-Infinity']
SCALARS = [
    '0', '-0', '1', '12', '-7', '1.5', '1e3', '1E+2', '-1.5e-3', '0.0', '9007199254740993', '-9007199254740993',
    '1e999', '-1e999', '1.7976931348623157e308', '1.8e308', '1e308', '1e309', '5e-324', '1e-999',
    'null', 'true', 'false', '""', '"a"', '"\\u00e9"', '"\\ud800"', '"\\ud83d\\ude00"', '"\\udc00\\ud800"', '"é"', '"한"',
    '"NaN"', '"Infinity"', '"-Infinity"', '"\\n"', '"\\/"', '"\\u0000"', '"a b"', '"[1,NaN]"',
]
NOISE = [
    'NaN', 'Infinity', '-Infinity', '-', '+', '1', '0', '.', 'e', 'E', '"', '[', ']', '{', '}', ':', ',', ' ', '\n', '\t', '\r',
    'N', 'I', 'n', 'nan', 'inf', '-NaN', '+Infinity', '+NaN', 'NAN', 'infinity', 'Inf', '//x\n', '/*x*/', ' ', '﻿',
    "'", 'null', 'x', '\x0c', '\x0b', '\\', '1.', '.5', '01', '0x10', '1e', 'True', 'None', 'undefined', '--', '\x00', '\x7f',
]
SEEDS = [
    '', ' ', 'NaN', 'Infinity', '-Infinity', '[NaN]', '[Infinity]', '[-Infinity]', '{"a":NaN}', '[NaN,Infinity,-Infinity]',
    ' NaN ', '\nNaN\n', 'NaN1', '1NaN', '[1NaN]', '[NaN1]', '-NaN', '+NaN', '[-NaN]', '[1.NaN]', '[1eNaN]', '[1e+NaN]',
    '[1-Infinity]', '1-Infinity', '--Infinity', '- Infinity', '-\nInfinity', '+Infinity', '[1Infinity]', '[1eInfinity]',
    '{NaN:1}', '{"a":1,NaN:2}', '{Infinity:1}', '{-Infinity:1}', '{NaN}', '{"a" NaN}', '{"a":NaN,}', '[NaN,]', '[,NaN]',
    'NaNNaN', 'NaN NaN', 'NaN,NaN', 'InfinityInfinity', 'Infinity-Infinity', '[Infinity-Infinity]', '[NaN-Infinity]',
    'NaNInfinity', '[NaN Infinity]', 'nan', 'NAN', 'Nan', 'inf', 'Inf', 'infinity', 'INFINITY', '-inf', 'Infinit', 'Infinityy',
    'NaNa', 'BaNaNa', '[NaN]]', '[[NaN]', '"NaN"', '["NaN",NaN]', '[NaN,"]', '[NaN /*x*/]', '[NaN] //x', '// NaN\n[1]',
    '{"a":[NaN,{"b":-Infinity}],"c":Infinity}', '[null,NaN,true]', '[nullNaN]', '[trueNaN]', '["a"NaN]', '[NaN"a"]', '[NaN[]]',
    '[[]NaN]', '[NaN{}]', '[NaN:1]', 'NaN:', ':NaN', ',NaN', 'NaN,', '[-]', '-', '[-,NaN]', '[1,-]', '[- 1]', '[-1]',
    '-Infinity1', '-InfinityNaN', '[-Infinity-Infinity]', '-Infinity-', 'Infinity.5', 'NaN.5', 'NaNe3', '-Infinitye3', '0NaN',
    '[1e999]', '[-1e999]', '[1.7976931348623157e308]', '[1.8e308]', '[1e309]', '{"a":1e999,"b":NaN}', '[9007199254740993]',
    '[1,2', '[1 2]', '{"a":1', '{"a"}', '{"a":}', '{a:1}', "{'a':1}", '[1,]', '{"a":1,}', '[01]', '[1.]', '[.5]', '[+1]', '[0x10]',
    '["\\x41"]', '["\\u12G4"]', '["a\tb"]', '["a\nb"]', '[tru]', '[nul]', '[True]', '[None]', '[undefined]', '﻿[1]',
    '[1]﻿', ' [1]', '[1]\x0c', '\x0b[1]', '[1] [2]', '[1],', '1 2', '"a" "b"', '{"a":1}{"b":2}', '{"a":1,"a":2}',
    '[ ]', '[" "]', '[1]\x00', '\x00', '["\\ud800"]', '["\\udc00"]', '"\\ud800\\u0041"', '[[[[[[[[[[1]]]]]]]]]]',
]


def spaced(text):
    return text if rng.random() < 0.8 else rng.choice([' ', '\n', '\t', '  ']) + text + rng.choice(['', ' ', '\n'])


def scalar():
    return rng.choice(LITERALS) if rng.random() < 0.22 else rng.choice(SCALARS)


def value(depth):
    r = rng.random()
    if depth >= 4 or r < 0.45:
        return spaced(scalar())
    if r < 0.75:
        return spaced('[' + ','.join(value(depth + 1) for _ in range(rng.randrange(0, 4))) + ']')
    members = (spaced(rng.choice(['"a"', '"b"', '""', '"NaN"', '"\\u00e9"'])) + ':' + value(depth + 1) for _ in range(rng.randrange(0, 4)))
    return spaced('{' + ','.join(members) + '}')


def mutated(text):
    for _ in range(rng.randrange(1, 3)):
        at = rng.randrange(0, len(text) + 1)
        r = rng.random()
        if r < 0.6 or not text:
            text = text[:at] + rng.choice(NOISE) + text[at:]
        elif r < 0.85:
            text = text[:at] + text[at + 1:]
        else:
            text = text[:at] + text[at - 1:at] + text[at:]
    return text


def documents():
    seen, docs = set(), []

    def add(doc):
        if doc not in seen and len(doc) <= 400:
            seen.add(doc)
            docs.append(doc)

    for seed in SEEDS:
        add(seed)
    while len(docs) < 1500:
        add(value(0))
    while len(docs) < 3200:
        add(mutated(value(rng.randrange(0, 3))))
    while len(docs) < 4000:
        add(''.join(rng.choice(NOISE + SCALARS + LITERALS) for _ in range(rng.randrange(1, 7))))
    return docs


def python_accepts(doc):
    try:
        json.loads(doc)
        return True
    except (ValueError, RecursionError):
        return False


def others(command, hexes):
    done = subprocess.run(command, input='\n'.join(hexes) + '\n', capture_output=True, text=True, check=True, cwd=HERE)
    answers = done.stdout.split()
    assert len(answers) == len(hexes), (command, len(answers), len(hexes))
    return answers


def main():
    docs = documents()
    hexes = [doc.encode('utf-8').hex() for doc in docs]
    go = others(['go', 'run', 'accept.go'], hexes)
    node = others(['node', 'accept.mjs'], hexes)
    go_version = subprocess.run(['go', 'env', 'GOVERSION'], capture_output=True, text=True, check=True).stdout.strip()
    node_version = subprocess.run(['node', '--version'], capture_output=True, text=True, check=True).stdout.strip()
    out = sys.stdout
    out.write(f'# hex of the document, then 1 (accepts) or 0: python {sys.version.split()[0]} json.loads, {go_version} json.Unmarshal into any, node {node_version} JSON.parse\n')
    for doc, encoded, g, n in zip(docs, hexes, go, node):
        out.write(f'{encoded}\t{int(python_accepts(doc))}\t{g}\t{n}\n')


if __name__ == '__main__':
    main()
