# base32

Zero-dependency **strict** [RFC 4648](https://www.rfc-editor.org/rfc/rfc4648)
base32 and base32hex codec. `#![no_std]` (needs only `alloc`),
`#![forbid(unsafe_code)]`, builds for `wasm32-unknown-unknown`, **zero external
dependencies**.

## Why strict

RFC 4648 §3.5 requires the spare low bits of a partial block's final character
to be zero, so **every byte string has exactly one base32 encoding**. The two
most widely used decoders do not enforce this:

```
CPython base64.b32decode("MY======") -> b"f"   (0x66, canonical)
CPython base64.b32decode("MZ======") -> b"f"   (0x66, non-canonical alias!)
Go   base32.StdEncoding("MZ======")  -> 0x66   (same, re-encodes to "MY======")
```

That is base32 **malleability**: distinct strings map to the same bytes. Over a
random differential corpus, CPython accepts **9547 / 26383** base32 and
**2471 / 6767** base32hex strings that are not canonical. For TOTP/2FA secrets,
content addressing, de-duplication and anything that signs or compares base32
text, that ambiguity is a bug. This crate decodes the canonical form **only**:

```rust
use base32::{encode, decode, decode_hex, DecodeError};

assert_eq!(encode(b"foobar"), "MZXW6YTBOI======");
assert_eq!(decode("MZXW6YTBOI======").unwrap(), b"foobar");
assert_eq!(decode("MZ======"), Err(DecodeError::NonZeroTrailingBits));
assert_eq!(decode_hex("CPNMUOJ1E8======").unwrap(), b"foobar");
```

`decode` is a bijection onto the set of strings it accepts; `is_canonical`
reports membership. [`DecodeError`] says *why* a string is not canonical
(`BadLength`, `BadChar`, `MisplacedPadding`, `BadPadding`,
`NonZeroTrailingBits`), which doubles as a malleability lint.

## CLI (`std` feature, on by default)

```
printf foobar | base32 enc      # -> MZXW6YTBOI======
printf MZXW6YTBOI====== | base32 dec   # -> foobar (raw bytes)
base32 hexenc   # base32hex encode    base32 hexdec  # strict base32hex decode
```

A non-canonical input exits non-zero with the reason on stderr.

## Verification

`make verify.base32` (from the repo root) checks hygiene, the wasm build, and:

- **encode** against CPython `base64` (Go `encoding/base32` agrees) + RFC 4648
  §10 vectors, 0 mismatch;
- **decode** against the CPython differential — this crate accepts exactly the
  canonical subset and rejects every non-canonical alias, 0 mismatch;
- an **exhaustive** proof at the partial-block quantum: decoding is a bijection
  (0..=3-byte tails, every value) and every non-zero-trailing-bits final symbol
  is rejected (all 32 symbols, each tail type);
- **robustness**: 2M random texts never panic and every accepted string is
  canonical; 1M random byte strings round-trip.

Oracle and generator: `research/round37/base32/`.
