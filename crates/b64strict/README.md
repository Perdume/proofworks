# b64strict

Base64 with exactly one spelling for every byte string, and a verified map of how 25 other
decoders read the rest.

Most base64 decoders accept many strings for one value. `aGVsbG8=` and `aGVsbG9=` are both
`hello` to Python (even with `validate=True`), Java, PHP's strict mode, Node and every browser's
`atob`; `ab==cd` is `69 b7 1d` to Python and PHP, `i` to Node, Ruby and Perl, and an error to Go
and Java; Node's `Buffer.from(s, 'base64')` never fails at all. Of 25 decoder calls across seven
runtimes, one (Ruby's `strict_decode64`) accepts only canonical input
([FINDINGS.md](FINDINGS.md), [LENIENCY.md](LENIENCY.md)). When a string is used as the identity
of its bytes (tokens, signatures, cache keys, revocation lists) or two services decode the same
string, that is a second value hiding in plain sight.

`b64strict` is:

- **a codec** (`STANDARD`, `STANDARD_NO_PAD`, `URL_SAFE`, `URL_SAFE_NO_PAD`) whose decoder
  accepts a string only if its encoder produces it (RFC 4648 §3.5 canonical encoding). Decode
  and encode are inverse bijections, checked by exhaustion (below). Errors name the rule and the
  byte offset. A constant-time path for secrets. As fast as the `base64` crate.
- **25 decoder models**: Python, Go, Node.js, browsers (WHATWG forgiving-base64), Java, Ruby,
  PHP and Perl calls, each reproducing its real runtime on all 614,181 strings of a recorded
  corpus.
- **a lint and CLI** built on them: how each decoder reads a string, what is non-canonical about
  it, how many one-byte edits each decoder still reads as the same bytes, JWT checks, and
  canonical rewriting.

The library is `no_std` (the codec needs no allocator; models and lint need `alloc`), has zero
dependencies, `#![forbid(unsafe_code)]`, and builds for `wasm32-unknown-unknown`.

## Use

```rust
use b64strict::{STANDARD, URL_SAFE_NO_PAD, ErrorKind};

assert_eq!(STANDARD.encode(b"hello"), "aGVsbG8=");
assert_eq!(STANDARD.decode("aGVsbG8=")?, b"hello");

let e = STANDARD.decode("aGVsbG9=").unwrap_err();     // same bits, other spelling
assert_eq!((e.kind, e.offset), (ErrorKind::NonCanonical, 6));
assert!(STANDARD.decode("aGVs bG8=").is_err());          // whitespace
assert!(STANDARD.decode("aGVsbG8").is_err());            // missing padding
assert!(URL_SAFE_NO_PAD.decode("a+/s").is_err());        // other alphabet

// No allocator: slices.
let mut buf = [0u8; 64];
let n = URL_SAFE_NO_PAD.decode_slice(b"prtY2duu", &mut buf)?;

// Secrets: no table lookups or branches on the data.
let key = STANDARD.decode_ct("c2VjcmV0IGtleSBieXRlcw==")?;

// How others read it (feature "alloc").
let report = b64strict::lint::lint(b"ab==cd");
for (bytes, models) in report.groups() { /* 3 groups */ }
let n = b64strict::model::Model::Node.decode(b"!!!!");   // Some([]): Node never fails
```

```
$ b64strict lint 'ab==cd'
input: "ab==cd" (6 bytes)
strict: not canonical under any codec
    standard         misplaced or excess padding '=' at offset 2
    ...
issues:
    padding-in-middle     '=' at offset 2 is followed by more data
read 3 ways:
    rejected               python-validate, go-std, ..., java, java-url, java-mime, ruby-strict, php-strict
    "i" (1 byte)           node, node-base64url, ruby, perl, perl-url
    69b71d (3 bytes)       python, python-urlsafe, php

$ b64strict variants aGVsbG8=          # one-byte edits read as the same bytes, per decoder
$ b64strict jws "$TOKEN"               # canonical segments? signature malleability
$ b64strict canon --from node 'aGVs bG9='     # -> aGVsbG8=  (what Node read, canonically)
$ b64strict check "$VALUE"             # exit 1 unless canonical: for CI and scripts
$ echo aGVsbG8= | b64strict decode     # strict decoding for shell pipelines
$ b64strict matrix                     # LENIENCY.md
```

Exit status: 0 canonical / ok, 1 rejected or findings, 2 usage or I/O error.

## What is guaranteed, and how it is checked

**Bijection** (`tests/bijection.rs`). For each of the four codecs C and every byte string s:
`C.decode(s) == Ok(b)` exactly when `C.encode(b) == s`. The decoder looks at a byte only
through its class (one of 64 symbol values, `=`, or "not a symbol"; the tables are checked
against RFC 4648 for all 256 bytes), so strings of class representatives stand for all strings:

| part | size per codec |
|---|---|
| every class string of length 0..=4 decodes as the reference checker and the constant-time path say; each accepted one re-encodes to itself; accepted counts per length equal the number of byte strings with an encoding of that length (16,843,008 of length 4 when padded) | 20,456,441 |
| every byte string of length 0..=3 round-trips | 16,843,009 |
| multi-quantum class strings over a reduced class alphabet, length 5..=8 (5..=12 in `verify-full`) | 6,722,800 (29,005,040) |
| random encodings (lengths 0..200) round-trip, equal an independent bit-stream encoder, and their random edits are accepted only if they re-encode to themselves | 200,000 (2,000,000) |

Beyond length 4 the argument rests on the decoder being a loop over four-symbol groups and a
final group, which the multi-quantum and random cases exercise; it is not a formal proof
of the loop.

**Models** (`tests/models.rs`). Each of the 25 models reproduces its runtime (CPython 3.13.18,
Go 1.24.7, Node.js 22.23.5, OpenJDK 21.0.13, Ruby 3.3.6, PHP 8.3.6, Perl 5.38.2) on all 614,181
corpus strings: exhaustive strings of length ≤ 4 over 20 bytes and of length 5–6 over 8 bytes,
150,000 mutated encodings, 500 long strings, every string quoted in FINDINGS.md and every probe
in LENIENCY.md. The test compares FNV-1a digests per block of 4,096 results with
`tests/data/oracle-record.tsv`; `make verify-full` re-runs the real runtimes and requires the
same record (no network needed).

**Constant time** (`src/ct.rs`). The constant-time encoder and decoder use arithmetic and masks
instead of table lookups and branches on data; for valid input they return exactly what the
table codec returns (checked on every symbol and every class string above). This is a property
of the source; the machine code is not inspected.

## Performance

1 MiB of random bytes, one core of a 2.3 GHz Xeon, `research/b64strict/bench` (the same input
through `base64` 0.22.1, whose `STANDARD` engine is also canonical by default):

| | b64strict | base64 0.22 |
|---|---|---|
| encode | 3,893 MiB/s | 3,895 MiB/s |
| decode | 2,749 MiB/s | 2,531 MiB/s |
| encode, constant time | 1,312 MiB/s | |
| decode, constant time | 919 MiB/s | |

## Scope, honestly

In Rust, the `base64` crate's default engines already reject non-canonical input, at the same
speed. What this crate adds is the exhaustive bijection check, `no_std` without
an allocator and without dependencies, the constant-time path, and above all the models: a
verified answer to "what will Python, Go, Node, a browser, Java, Ruby, PHP and Perl do with this
string", for linting, for canonicalizing what a lenient peer meant, and for finding parser
differentials. The models are pinned to the runtime versions above; a runtime that changes its
decoder (CPython did in a 3.13 patch release, FINDINGS F2) shows up as record drift in
`make verify-full`.

## Gate

`make verify` (about 30 s on 4 vCPU): hygiene, wasm builds, bijection, models against the
record, canonical-model survey, findings, lint, LENIENCY.md up to date, CLI.
`make verify-full` adds the real-runtime re-record, the spellings recount and the deep bijection
run. See the [Makefile](Makefile).
