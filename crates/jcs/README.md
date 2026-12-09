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

## CLI

With the default `std` feature (argument or stdin):

```
$ jcs '{ "b": 1, "a": [2e-3, 4.50] }'
{"a":[0.002,4.5],"b":1}
$ echo '{"z":"xA","a":1}' | jcs
{"a":1,"z":"xA"}
```

## License

MIT OR Apache-2.0.
