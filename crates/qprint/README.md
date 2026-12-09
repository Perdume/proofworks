# qprint

Zero-dependency **quoted-printable** codec
([RFC 2045 §6.7](https://www.rfc-editor.org/rfc/rfc2045#section-6.7)) for
Rust, matching Python's `binascii.b2a_qp` / `a2b_qp` (the code behind `quopri`
and Python's whole email stack) byte for byte. `#![no_std]` (uses `alloc`),
`#![forbid(unsafe_code)]`, builds for `wasm32-unknown-unknown`.

Quoted-printable keeps mostly-ASCII email bodies and MIME parts readable while
staying 7-bit safe. The rules people get wrong are the ones this crate pins:

- Trailing whitespace before a line break is encoded (`"end "` becomes `end=20`).
- Lines are soft-wrapped at 76 columns with `=` plus a newline, using CRLF or
  LF to match the input.
- In text mode `\n` and `\r\n` are line endings; in binary mode they are
  encoded as `=0D` / `=0A`.
- A line that is only `.` is encoded as `=2E` (safe for SMTP).
- Header mode (RFC 2047 "Q") writes space as `_` and encodes a literal `_`.
- Decoding never fails: `=XX` in either case decodes, `=` plus newline is a
  soft break, and an `=` not followed by hex stays as it is.

## Usage

```rust
use qprint::{encode_default, decode_default, encode, decode};

assert_eq!(encode_default(b"caf\xc3\xa9"), b"caf=C3=A9");
assert_eq!(encode_default(b"end "), b"end=20");
assert_eq!(decode_default(b"soft=\r\nbreak"), b"softbreak");

// encode(data, quotetabs, istext, header) and decode(data, header)
// take the same flags as binascii.b2a_qp / a2b_qp.
assert_eq!(encode(b"a b", false, true, true), b"a_b");
assert_eq!(decode(b"a_b", true), b"a b");
```

## CLI

```
$ printf 'caf\xc3\xa9 end \n' | qprint enc
caf=C3=A9 end=20
$ printf 'caf=C3=A9' | qprint dec
café
```

Modes: `enc`, `enc-tabs` (quote spaces and tabs), `enc-header`, `enc-binary`,
`dec`, `dec-header`.

## Guarantees checked by `make verify.qprint`

- **Oracle**: 807 inputs in all four encode flag combinations and 1,669 decode
  inputs in both modes, against CPython's `binascii`.
- **Round trip**: 300k random byte strings decode back to themselves.
- **Robustness**: 500k random inputs decode without panicking.

Oracle generator: [`research/round46/qprint`](../../research/round46/qprint).
`make verify-full` regenerates it (needs Python 3).

## License

MIT OR Apache-2.0.
