# jsonguard

Zero-dependency (`no_std` + `alloc`, `forbid(unsafe_code)`) **strict** JSON
parser (RFC 8259) with a **lossless number model** and a detector for JSON that
Go, Python and Node read into *different* values.

## Why

JSON is the lingua franca between services, but the standard libraries disagree
on edge values — and a disagreement between the service that *validates* a
payload and the one that *acts* on it is a real vulnerability. From differential
testing (research/round17) of Go `encoding/json`, Python `json.loads` and Node
`JSON.parse`:

| input                        | Go           | Python      | Node         |
|------------------------------|--------------|-------------|--------------|
| `9007199254740993` (2^53+1)  | `…992` (f64) | **exact**   | `…992` (f64) |
| `100000000000000000001`      | `1e20`       | **exact**   | `…000`       |
| `1e999`                      | **error**    | `Infinity`  | `Infinity`   |
| `NaN` / `Infinity`           | **reject**   | **accept**  | **reject**   |
| `"\ud800"` (lone surrogate)  | `U+FFFD`     | preserved   | preserved    |
| `-0` (`-0.0` parts nobody)   | `-0.0`       | **`0`**     | `-0.0`       |
| `[[[…` 9,999 levels deep     | read         | **error**   | read         |
| `[[[…` 10,001 levels deep    | **error**    | **error**   | read         |

A large id or amount that one service reads exactly and another rounds can route
an action to the wrong record; a `NaN` one service rejects and another accepts
splits validation from execution.

## Use

```rust
use jsonguard::{parse, hazards, is_divergent, classify_number, NumberKind, Hazard, Value};

// Strict parse; numbers keep their exact source token (never pre-rounded).
let v = parse(br#"{"id": 100000000000000000001}"#).unwrap();
if let Value::Object(m) = &v {
    if let Value::Number(n) = &m[0].1 {
        assert_eq!(n.raw, "100000000000000000001");      // lossless
        assert_eq!(n.kind, NumberKind::UnsafeInteger);   // Go/Node would round this
    }
}

// Classify a number token directly.
assert_eq!(classify_number(b"9007199254740992"), NumberKind::SafeInteger); // 2^53
assert_eq!(classify_number(b"9007199254740993"), NumberKind::UnsafeInteger);
assert_eq!(classify_number(b"1e999"), NumberKind::Overflow);

// Detect divergence before trusting a document.
assert_eq!(hazards(br#"{"n": 1e999}"#), vec![Hazard::Overflow]);
assert_eq!(hazards(br#"{"n": NaN}"#), vec![Hazard::NanInfinityLiteral]); // Python accepts
assert!(is_divergent(br#"{"id": 9007199254740993}"#));
assert!(!is_divergent(br#"{"ok": true, "n": 0.1}"#));

// Depth is a hazard of its own past the deepest nesting all three read.
use jsonguard::{nesting, NESTING_ALL_READ};
let deep = ["[".repeat(10_000), "]".repeat(10_000)].concat();
assert_eq!(nesting(deep.as_bytes()), 10_000);
assert_eq!(hazards(deep.as_bytes()), vec![Hazard::DeepNesting]); // Python: RecursionError
assert_eq!(NESTING_ALL_READ, 9_998);

// Still JSON: `parse` stops at 128 levels, `validate` judges any depth.
use jsonguard::{validate, ErrorKind};
assert_eq!(parse(deep.as_bytes()).unwrap_err().kind, ErrorKind::DepthLimit);
assert_eq!(validate(deep.as_bytes()), Ok(()));
assert_eq!(validate(b"[1,]").unwrap_err().pos, 3); // where parse says it is wrong
```

CLI (`std` feature):

```
$ jsonguard parse  '{"n": 1e999}'     # OK: valid JSON (RFC 8259)
$ jsonguard detect '{"n": 1e999}'
HAZARD	Overflow                      # exit 1
$ jsonguard detect '{"n": 1}'
ok: no hazard found (bytes that are not UTF-8 and data after the value are not compared)
```

## Nesting

How deep a document may nest is not in RFC 8259 (section 9 leaves it to the
implementation), and the three parsers part on it:

| reader | reads | then |
|---|---|---|
| Python `json` (CPython 3.13) | 9,998 levels | `RecursionError` from 9,999 |
| Go `encoding/json` | 10,000 levels | "exceeded max depth" from 10,001 |
| Node `JSON.parse` | every document tried, the deepest 1,048,576 levels | |

A level is an array or an object open around the value; arrays, objects and
the two in turn count alike, and an empty innermost array counts as much as a
full one. `hazards()` reports `DeepNesting` for a document deeper than 9,998
levels (`NESTING_ALL_READ`), and `nesting()` tells how deep a document goes.
The detector itself reads any depth: it keeps the open arrays and objects in a
list, not on the call stack, so a document of a million brackets is answered
on a thread with 256 KiB of stack.

Python's number is that of CPython 3.13, with `json.loads` called from the top
of a script on Linux. Other builds of CPython have other limits, and those are
not in the detector: CPython sets its limit on C recursion to 3,000 on Windows
where it is 10,000 on Linux and macOS, CPython 3.12.3 read 9,997 levels, and
CPython 3.11.18 read 995, because up to 3.11 the limit is the interpreter's own
recursion limit (1,000) less the depth of the calling code. From 3.14 on
CPython goes by the stack it has left, and can read more or less than 3.13:
3.14.6 read about 40,000 levels with the usual 8 MiB of stack and about 4,800
with 1 MiB. To try an interpreter:
`python3.11 -I research/round17/json/nesting_py.py /tmp/out.tsv`.

The strict parser has a limit of its own: `parse` reads at most 128 arrays and
objects open at once (`MAX_DEPTH`) and answers `DepthLimit` at the bracket
that would open one more, since it builds a tree that is as deep as the
document. A document inside that limit is inside every limit above.

`validate` is the same judgement without the tree, and so without the limit:
whether a document is strict JSON however deep it goes, with the open arrays
and objects kept in a list and not on the call stack, like the detector. It
reads scalars with `parse`'s own code, so the two agree on every document
`parse` judges, error kind and byte included; a document `parse` stops at its
limit is read on. The `jsonguard parse` command is `validate`.

## Bytes

The table above hands every parser the same text. A service gets bytes, and
how they become text is a step of its own that the readers take differently.
What eight ways of reading JSON in the three languages did with 70 documents
is recorded in `tests/data/bytes-record.tsv` (research/round17/json/bytes;
`make verify-full` runs them again and compares):

| reader | byte order mark | UTF-16, UTF-32 | a byte in a string that is not UTF-8 | a sequence cut short | a surrogate in UTF-8 form (`ED A0 80`) | more after the value |
|---|---|---|---|---|---|---|
| Go `json.Unmarshal` | refused | refused | U+FFFD | U+FFFD a byte | U+FFFD a byte | refused |
| Go `json.Decoder`, one `Decode` | refused | refused, but `31 00 32 00` (the number 12) is **1** | U+FFFD | U+FFFD a byte | U+FFFD a byte | **first value** |
| Python `json.loads` of bytes | **dropped** | **read** | refused | refused | **the surrogate** | refused |
| Python `json.loads(b.decode())` | refused | refused | refused | refused | refused | refused |
| Node `JSON.parse(b.toString())` | refused | refused | U+FFFD | U+FFFD a sequence | U+FFFD a byte | refused |
| Node fatal `TextDecoder` | **dropped** | refused | refused | refused | refused | refused |
| Node `Response.json()` | **two dropped** | refused | U+FFFD | U+FFFD a sequence | U+FFFD a byte | refused |
| Node `require()` | **dropped** | refused | U+FFFD | U+FFFD a sequence | U+FFFD a byte | refused |

`hazards()` drops a byte order mark as those readers do and reads on:
`ByteOrderMark` is a document that starts with one (or two) and that one of
them reads after it, and the hazards of what follows are reported with it.
That is JSON, for Node; after a single mark it is also JSON with `NaN` in it,
which Python alone reads, where Python can decode the bytes. Bytes that Python
decodes as UTF-16 or UTF-32 (a byte order mark of either, or zero bytes where
ASCII text in either has them, as `json.detect_encoding` decides) are decoded
as Python decodes them, lone surrogates kept: `Utf16OrUtf32` is such a
document whose text Python reads, an integer of more than 4,300 digits being
what it refuses besides what is not JSON. (How deep it may nest depends on the
version, so depth does not take a document out.) The hazards of that text are
not reported, as no other reader reads it. The other columns are not modelled
yet, and `jsonguard detect` says so when it finds nothing: `tests/bytes.rs`
lists the recorded documents the readers part on that the detector does not
flag (GAPS.md G29).

## Guarantees (`make verify`)

- zero external dependencies, `no_std` + `alloc`, `forbid(unsafe_code)`, builds for `wasm32-unknown-unknown`;
- the number classifier is exact at the 2^53 safe-integer boundary;
- `hazards()` flags exactly the 8 corpus documents the three reference parsers
  read differently, and none of the convergent ones but `bom_prefix`, which
  they read alike as text and differently as bytes (`ByteOrderMark`);
- `DeepNesting` is reported for exactly the recorded documents the three do not
  all read: 50 documents, five shapes at ten depths around the two limits, with
  the first depth each parser refuses (`tests/data/nesting-record.tsv`;
  `make verify-full` runs the three parsers again and compares);
- the detector reads any depth without the call stack: 11 documents nested
  1,000,000 deep are answered on a thread with 256 KiB of stack;
- the strict parser's accept/reject matches RFC 8259 on every corpus case, and
  it reads 128 levels of nesting and answers `DepthLimit` at the next bracket;
- the strict parser takes the bytes of a string exactly when they are UTF-8
  (RFC 3629): 1,337,472 strings of four bytes from 0x80 up are accepted or
  refused as Rust's `str::from_utf8` judges them;
- `validate` gives `parse`'s answer, error kind and byte, on every document
  `parse` judges, and on those it stops at for depth the answer of a separate
  recursive parser without a limit (150,000 generated documents, a quarter of
  them deeper than 128 levels, every kind of error among them, and 200,000
  random byte strings); 12 documents nested 1,000,000 deep are validated on
  a thread with 256 KiB of stack;
- of the 70 documents in the bytes record, a document is flagged exactly when
  the eight readers part on it, but for those `tests/bytes.rs` still lists as
  not flagged yet.

Scope: general JSON parsers abound (`serde_json`, etc.) and JSONTestSuite covers
conformance; Bishop Fox's "JSON interoperability vulnerabilities" (2017)
documented this divergence class. The point here is a `no_std`, zero-dep tool
that *preserves* numbers losslessly and *detects* the specific values two
services will read differently — a defensive check, not another general parser.
Strings are kept as UTF-16 code units so unpaired surrogates round-trip; the
parser accepts them and the detector warns. Overflow detection is exact via
`f64` parsing.
