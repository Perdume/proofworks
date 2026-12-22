# What three JSON parsers accept

Evidence for the JSON checks of [proofkit](../../../crates/proofkit) (`proofkit check json`,
the `json/...` rules of `proofkit scan`): measurements of CPython's `json`, Go's
`encoding/json` and Node's `JSON.parse`, the three readers those checks compare.

| script | what it measures | result |
|---|---|---|
| `accept.py` (with `accept.go`, `accept.mjs`) | which of the three accept each of 4,000 generated documents: valid JSON, JSON with `NaN`, `Infinity` and `-Infinity` in and out of place, and near misses | [`crates/proofkit/tests/data/json-accept.tsv`](../../../crates/proofkit/tests/data/json-accept.tsv), replayed by `tests/oracle.rs` |
| `depth.py`, `depth.go`, `depth.mjs` | how deep arrays may nest before each parser refuses the document | [LOG.txt](LOG.txt) |
| `encoding.py`, `encoding.go`, `encoding.mjs` | what each makes of a byte that is not UTF-8, in and outside a string, and of a byte order mark | [LOG.txt](LOG.txt) |

Run from the repository root (Python 3, Go and Node on the `PATH`):

```sh
python3 research/proofkit/json-readers/accept.py > crates/proofkit/tests/data/json-accept.tsv
python3 research/proofkit/json-readers/depth.py; go run research/proofkit/json-readers/depth.go; node research/proofkit/json-readers/depth.mjs
python3 research/proofkit/json-readers/encoding.py; go run research/proofkit/json-readers/encoding.go; node research/proofkit/json-readers/encoding.mjs
```

## Results (2026-12-09; CPython 3.13.18, Go 1.24.7, Node 22.23.5, Linux x86-64)

**Who accepts what.** Of the 4,000 documents, 887 are read by all three, 656 by Python only,
148 by Python and Node but not Go, and 2,309 by none. No other combination occurs.

- Python only: every one of the 656 is strict JSON once each `NaN`, `Infinity` and
  `-Infinity` that stands where a value may stand is taken for a value. Python refuses the
  same literals anywhere else, as everybody does: `1NaN`, `-NaN`, `+Infinity`, `{NaN: 1}`,
  `[1-Infinity]`, `NaNNaN`.
- Not Go: every one of the 148 holds a number beyond the range of a float64 (`1e999`,
  `1.8e308`). Go's `Unmarshal` into `any` returns an error for it; Python and Node read
  infinity. This is the `json/overflow` rule of the engine (`jsonguard`).

The test in `crates/proofkit/tests/oracle.rs` replays the corpus: what `check json` and
`scan` say about who accepts a document must be what the three did.

**Depth.** JSON sets no limit on nesting and lets a parser set one (RFC 8259, section 9).
Go reads 10,000 levels of arrays and refuses 10,001 (`exceeded max depth`). CPython 3.13
reads 9,998 and raises `RecursionError` at 9,999, whatever `sys.getrecursionlimit()` says
(1,000 here: the bound is CPython's own limit on recursion in C code, a constant of the
build). CPython 3.14 goes by the stack it has left instead: 3.14.6 read about 40,000 levels
with the usual 8 MiB and about 4,800 with 1 MiB. Node read 50,000,000 levels; no limit was
found. proofkit's checks read a document of any depth (`jsonguard::validate`), and one
deeper than all three read (9,998 levels) is reported as `json/deep-nesting`: valid JSON
that some of them refuse. Until G33 they stopped at 128 levels and reported a deeper
document as not checked (`json/not-checked`).

**Bytes that are not UTF-8.** Inside a string, Go replaces a wrong byte with U+FFFD and
reads the document; so does Node when the bytes are decoded the usual way
(`Buffer.toString`, `Response.json`, `require` of a `.json` file); Python's
`json.loads(bytes)` raises `UnicodeDecodeError`, and so does a `TextDecoder` created with
`fatal: true`. For a truncated sequence Go writes two U+FFFD and Node one, so even the two
that read it do not read the same string. Outside a string all refuse.

**A byte order mark.** Refused by Go, by `JSON.parse` of a string that still has it, and by
Python's `json.loads` of a `str`. Read by Python's `json.loads` of the bytes, by
`Response.json`, by `require` of a `.json` file and by a `TextDecoder`, which all drop the
mark while decoding. `check json` and `scan` report such a document as
`json/byte-order-mark`, with whatever the readers part on in the JSON after the mark, and
one in UTF-16 or UTF-32, which Python's `json.loads` of the bytes alone reads, as
`json/utf16-or-utf32` (measured in [`research/round17/json/bytes`](../../round17/json/bytes)).
