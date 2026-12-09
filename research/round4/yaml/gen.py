"""Generate small YAML docs probing duplicate keys, merge keys, anchors, tags,
and numeric/bool coercions relevant to K8s/CI config parsing."""
import json, random
R = random.Random(7)

DUP = [
    "a: 1\na: 2\n",                       # duplicate scalar key
    "a: 1\nb: 2\na: 3\n",
    "{a: 1, a: 2}\n",                    # flow dup
    "a: 1\n? a\n: 2\n",                  # explicit + implicit same key
    "a:\n  b: 1\n  b: 2\n",             # nested dup
    "'a': 1\na: 2\n",                   # quoted vs plain same key
    "a: &x 1\na: 2\n",
    "true: 1\nTrue: 2\n",               # bool-coerced keys
    "1: a\n1.0: b\n",                   # int/float key equality
    "~: a\nnull: b\n",                 # null key forms
    "0o10: a\n8: b\n",                 # octal
]
MERGE = [
    "base: &b {x: 1, y: 2}\nm:\n  <<: *b\n  y: 9\n",
    "base: &b {x: 1}\nm:\n  <<: *b\n  <<: {x: 2}\n",   # repeated merge keys
    "l: &l [1,2]\nm:\n  <<: *l\n",                       # merge of sequence
]
TYPE = [
    "on: 1\n",            # Norway/bool-ish (on/off/yes/no)
    "off: 1\n",
    "yes: 1\n",
    "no: 1\n",
    "v: 0o17\n",         # octal int
    "v: 0x1F\n",
    "v: 1_000\n",        # underscore int
    "v: .inf\n",
    "v: .nan\n",
    "v: 2026-12-09\n",   # date scalar
    "v: 00:30\n",        # sexagesimal (yaml1.1)
    "v: y\n",            # single-char bool (1.1)
    "v: +.inf\n",
    "v: 012\n",          # leading zero
    "v: !!str 1\n",      # explicit tag
]
ANCHOR = [
    "a: &x [1]\nb: *x\n",
    "a: &x {k: 1}\nb: *x\n",
    "a: *undef\n",                      # undefined alias
    "a: &x 1\nb: &x 2\nc: *x\n",       # redefined anchor
]

DOCS = DUP + MERGE + TYPE + ANCHOR
json.dump(DOCS, open("/tmp/probe_r4/yaml/docs.json", "w"))
print(len(DOCS), "docs")
