# jcs

A zero-dependency [RFC 8785](https://www.rfc-editor.org/rfc/rfc8785) **JSON
Canonicalization Scheme (JCS)** — verified against the official
[`cyberphone/json-canonicalization`](https://github.com/cyberphone/json-canonicalization)
test vectors and an ECMAScript `JSON.stringify` number differential.

```rust
use jcs::canonicalize;

assert_eq!(
    canonicalize(r#"{ "b": 1, "a": [2e-3, 4.50] }"#).unwrap(),
    r#"{"a":[0.002,4.5],"b":1}"#
);
```

JCS produces a single canonical byte sequence for a JSON value, so independent
parties that hold the same data compute the same bytes and can **sign or hash**
them (it underpins signed JSON such as JWS/JAdES and verifiable credentials).
The subtle parts are all here: object keys are sorted by their **UTF-16 code
units** (not code points or UTF-8 bytes), numbers use the **ECMAScript
`Number`** formatting rule, and strings use the minimal JSON escaping.

## Why this crate

- **Zero dependencies.** `#![no_std]` + `alloc`, `#![forbid(unsafe_code)]`, no
  external crates, builds for `wasm32-unknown-unknown`. It drops into a signing
  service, an edge worker, or a WASM sandbox with no supply-chain surface.
- **Officially verified.** Every build canonicalizes the official RFC 8785 test
  vectors byte-for-byte and checks 30k number-formatting cases differentially
  against node's `JSON.stringify` — **0 mismatches**.
- **ECMAScript-exact numbers.** The shortest round-tripping digits come from the
  core float formatter; a big-integer halfway test reproduces ECMAScript's
  **round-half-to-even** tie-breaking, which the core formatter does not do (it
  differs on a handful of exact ties). 1M random doubles format without panic
  and every finite value round-trips exactly.

## Behavior

- **Numbers:** ECMAScript `Number::toString` — fixed notation for
  `1e-6 ≤ |x| < 1e21`, exponential otherwise; `-0` prints `0`; the shortest
  decimal that round-trips, ties to even.
- **Keys:** objects sorted by the UTF-16 code-unit sequence of each key, so an
  astral-plane key (lead surrogate `0xD83D`) sorts before `U+FB33`.
- **Strings:** escape `"` and `\`, the short escapes `\b \t \n \f \r`, and
  `U+0000..U+001F` as lowercase `\u00xx`; everything else (including non-ASCII)
  is emitted as UTF-8, with no Unicode normalization.
- **Structure:** no whitespace; arrays keep order.
- **Nesting:** at most 128 arrays and objects open at once (`MAX_DEPTH`). A
  document that goes deeper is `Error::TooDeep`, an error of its own and not
  "not JSON": RFC 8259 (section 9) lets an implementation set the limit, and
  the parser, the writer and the destructor of the value each go one level
  down the call stack for a level of the document.

## What has no canonical form

RFC 8785 canonicalizes I-JSON (section 3.1), and asks an application that
checks a signature to verify that what it received is I-JSON before it acts on
it (section 5). `canonicalize` is that check: a document outside I-JSON is an
error, not a best guess.

| document | `canonicalize` | why |
|---|---|---|
| `{"a":1,"a":2}` | `Error::DuplicateName` | the names in an object are unique (section 3.1); which value is meant is not for a canonical form to decide |
| `{"a":1,"\u0061":2}` | `Error::DuplicateName` | the same name, written two ways |
| `1e999` | `Error::NotADouble` | numbers are IEEE 754 doubles and this would be Infinity (section 3.2.2.3: end with an error) |
| `"\ud800"` | `Error::LoneSurrogate` | a surrogate without its pair is not Unicode text (section 3.2.2.2: end with an error) |
| `[9007199254740993]` | `[9007199254740992]` | not an error: read as the nearest double, as ECMAScript reads it |

A parser that keeps the first of two values and one that keeps the last read
`{"a":1,"a":2}` differently, so a signature over either reading would cover a
document the signer did not write. `parse` alone still reads such a document
the way ECMAScript's `JSON.parse` does (the name keeps its first place and
takes the last value), for a caller who wants that reading and then
`canonicalize_value`.

## Hostile input

`parse` and `canonicalize` answer whatever they are given: five million
brackets on one line are `TooDeep` on a thread with 256 KiB of stack, and an
object of 400,001 members in which every key comes twice is read in a fifth of
a second (it took 106 seconds while each new key was compared with every
member read so far; keys are indexed once an object has more than 32).

## CLI

With the default `std` feature (argument or stdin):

```
$ jcs '{ "b": 1, "a": [2e-3, 4.50] }'
{"a":[0.002,4.5],"b":1}
$ echo '{"z":"xA","a":1}' | jcs
{"a":1,"z":"xA"}
$ jcs '{"a":1,"a":2}'
jcs: no canonical form: an object names a member more than once (RFC 8785 takes I-JSON, where names are unique)
```

Exit status 0 with the canonical form on standard output, 1 for a document
that has none (nothing is printed on standard output), 2 for a usage or I/O
error.

## License

MIT OR Apache-2.0.
