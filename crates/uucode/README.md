# uucode

Zero-dependency **uuencode / uudecode** for Rust: a line codec that matches
Python's `binascii.b2a_uu` / `a2b_uu` byte for byte, plus the classic
`begin <mode> <name>` ... `end` file envelope written by POSIX `uuencode(1)`
(`.uu` files, old email attachments, Usenet). `#![no_std]` (uses `alloc`),
`#![forbid(unsafe_code)]`, builds for `wasm32-unknown-unknown`.

Python removed its `uu` module in 3.13; `binascii`'s line functions are still
there, and this crate follows them exactly, including:

- the one-byte length prefix on every line,
- short lines padded with zero bits instead of rejected,
- `` ` `` (0x60) accepted in place of a space (and written instead of a space
  when `backtick` is set),
- the same "Illegal char" and "Trailing garbage" error conditions.

## Usage

```rust
let line = uucode::b2a_uu(b"Cat", false).unwrap();
assert_eq!(line, b"#0V%T\n");
assert_eq!(uucode::a2b_uu(&line).unwrap(), b"Cat");

let file = uucode::uuencode(b"Cat", 0o644, "pet", false);
let got = uucode::uudecode(&file).unwrap();
assert_eq!((got.mode, got.name.as_str(), got.data.as_slice()), (0o644, "pet", &b"Cat"[..]));
```

## CLI

```
$ printf 'Cat' | uucode encode pet.txt
begin 644 pet.txt
#0V%T
 
end
$ printf 'Cat' | uucode encode pet.txt | uucode decode
Cat
```

## Guarantees checked by `make verify.uucode`

- **Oracle**: 556 encode inputs (with and without backtick) and 3,182 decode
  lines against CPython's `binascii`.
- **Round trip**: 300k random lines and 20k random files through the envelope.
- **Robustness**: 500k random lines decode without panicking.

The line codec has a live oracle; the file envelope is checked by round trip
and structure, since Python no longer ships `uu`.

Oracle generator: [`research/round48/uucode`](../../research/round48/uucode).
`make verify-full` regenerates it (needs Python 3).

## License

MIT OR Apache-2.0.
