import json
import os
HERE = os.path.dirname(os.path.abspath(__file__))
# Each case is a raw JSON *document* (bytes). We compare how Go/Python/Node
# stdlib parse it: accept/reject, and the normalized value.
cases = {
    "bigint_over_2p53":   '{"n": 9007199254740993}',          # 2^53+1, loses precision in float64
    "bigint_over_2p63":   '{"n": 100000000000000000001}',     # > u64, exact only in bigint langs
    "huge_exp":           '{"n": 1e999}',                      # overflows float64 -> inf
    "neg_huge_exp":       '{"n": -1e999}',
    "nan_literal":        '{"n": NaN}',                        # not valid JSON per RFC 8259
    "inf_literal":        '{"n": Infinity}',
    "dup_key":            '{"a": 1, "a": 2}',                  # last-wins? error?
    "dup_key_types":      '{"a": 1, "a": "x"}',
    "lone_surrogate":     '{"s": "\\ud800"}',                  # unpaired high surrogate
    "surrogate_pair":     '{"s": "\\ud83d\\ude00"}',           # valid pair (emoji)
    "leading_zero":       '{"n": 01}',                         # invalid
    "plus_number":        '{"n": +1}',                         # invalid
    "trailing_comma":     '{"a": 1,}',                         # invalid
    "trailing_data":      '{"a": 1}x',                         # invalid (extra after value)
    "bom_prefix":         '﻿{"a": 1}',                    # BOM before document
    "neg_zero":           '{"n": -0}',                         # an integer to Python, which has no -0 among them
    "neg_zero_frac":      '{"n": -0.0}',
    "neg_zero_exp":       '{"n": -0e5}',
    "frac_precision":     '{"n": 0.1}',
    "deep_frac":          '{"n": 1.0000000000000002}',
    "empty_doc":          '',                                   # empty input
    "bare_value":         '42',                                 # top-level scalar
}
json.dump({"cases": cases}, open(os.path.join(HERE, "cases.json"), "w"))
print(len(cases), "JSON documents")
