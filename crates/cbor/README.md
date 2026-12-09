# cbor

A zero-dependency [RFC 8949](https://www.rfc-editor.org/rfc/rfc8949) **CBOR**
decoder and **Core Deterministic** encoder — verified against the official
RFC 8949 Appendix A test vectors.

```rust
use cbor::{decode, encode, diagnostic, Value};

// A half-float decodes to 1.0 and re-encodes to the shortest float (half).
let v = decode(&[0xf9, 0x3c, 0x00]).unwrap();
assert_eq!(v, Value::Float(1.0));
assert_eq!(encode(&v), vec![0xf9, 0x3c, 0x00]);

// Map keys are emitted in deterministic (bytewise) order, whatever the
// insertion order.
let m = Value::Map(vec![
    (Value::text("b"), Value::Unsigned(2)),
    (Value::text("a"), Value::Unsigned(1)),
]);
assert_eq!(encode(&m), vec![0xa2, 0x61, b'a', 0x01, 0x61, b'b', 0x02]);

// Diagnostic notation for inspection.
let v = decode(&hexlit("8301820203820405")).unwrap(); // [1,[2,3],[4,5]]
assert_eq!(diagnostic(&v), "[1, [2, 3], [4, 5]]");
# fn hexlit(_: &str) -> Vec<u8> { vec![0x83,0x01,0x82,0x02,0x03,0x82,0x04,0x05] }
```

CBOR is the compact binary serialization behind COSE (RFC 9052), CWT, WebAuthn /
FIDO2, and CoAP. The hard part is not decoding but **deterministic encoding**
(RFC 8949 §4.2.1): equal values must produce identical bytes, because signature
and hashing schemes such as COSE sign the encoded form. That requires choosing
the shortest integer and float encodings, using definite lengths, and sorting
map keys — a small slip silently breaks interoperability or a signature.

## Why this crate

- **Zero dependencies.** `#![no_std]` + `alloc`, `#![forbid(unsafe_code)]`, no
  external crates, builds for `wasm32-unknown-unknown`. It drops into a WebAuthn
  server, embedded firmware, or a WASM sandbox with no supply-chain surface.
- **Officially verified.** Every build decodes all 82 RFC 8949 Appendix A
  vectors and re-encodes each to its canonical bytes — **0 mismatches** — with
  the 17 non-preferred inputs (float Inf/NaN as single/double, indefinite-length
  items) canonicalizing to their deterministic form, and 60 decoded values
  additionally checked against published diagnostic notation.
- **Deterministic & panic-free.** The encoder is canonical: shortest float that
  preserves the exact value (NaN → canonical half), minimal integer width,
  definite lengths, bytewise-sorted map keys. 500k fuzzed byte strings never
  panic the decoder, and encoding is idempotent; 200k constructed values survive
  `encode → decode → encode` unchanged.

## Behavior

- **Decode:** all major types, definite and indefinite byte/text strings,
  arrays, maps, tags (kept, not interpreted — so bignum tags round-trip
  byte-exact), simple values and `undefined`, and half/single/double floats.
  Rejects reserved additional-info 28–30, stray breaks, invalid UTF-8, and
  trailing data; depth-limited.
- **Encode (Core Deterministic, §4.2.1):** minimal-width integers; shortest
  float preserving the exact value; definite lengths (indefinite inputs
  canonicalize); map keys sorted bytewise by their encodings.
- **Also:** `diagnostic()` for Extended Diagnostic Notation, and
  `decode_prefix()` for CBOR sequences (RFC 8742).

## CLI

With the default `std` feature:

```
$ cbor diag  a26161016162820203     # decode -> diagnostic notation
{"a": 1, "b": [2, 3]}
$ cbor canon fa7f800000             # re-encode deterministically (f32 Inf -> f16)
f97c00
```

## License

MIT OR Apache-2.0.
