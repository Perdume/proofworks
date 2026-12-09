# checksum

Zero-dependency data checksums for Rust: **CRC-32** (IEEE 802.3), **CRC-32C**
(Castagnoli), **Adler-32** and **CRC-64/XZ** (ECMA-182). `#![no_std]`, no
`unsafe`, no allocation, no external crates, builds for `wasm32-unknown-unknown`.

These four are the integrity checks under everyday formats — CRC-32 in gzip,
zlib and PNG; CRC-32C in iSCSI, SCTP, ext4 and Btrfs; Adler-32 in the zlib
stream header; CRC-64/XZ in `.xz`. Each matches its reference bit for bit:

| function   | reference                        | `"123456789"` check value |
|------------|----------------------------------|---------------------------|
| `crc32`    | `zlib.crc32`, Go `crc32.IEEE`    | `0xcbf43926`              |
| `crc32c`   | Go `crc32.Castagnoli`            | `0xe3069283`              |
| `adler32`  | `zlib.adler32`                   | `0x091e01de`              |
| `crc64_xz` | Go `crc64.ECMA`, `.xz`           | `0x995dc9bbdf1939fa`      |

The *check value* — the checksum of the nine ASCII bytes `123456789` — is the
standard one-line way to confirm an implementation, published for every
algorithm in the [RevEng CRC catalogue](https://reveng.sourceforge.io/crc-catalogue/).

## Usage

One-shot:

```rust
use checksum::{crc32, crc32c, adler32, crc64_xz};
assert_eq!(crc32(b"123456789"),    0xcbf43926);
assert_eq!(crc32c(b"123456789"),   0xe3069283);
assert_eq!(adler32(b"123456789"),  0x091e01de);
assert_eq!(crc64_xz(b"123456789"), 0x995dc9bbdf1939fa);
```

Incremental (feed the input in any number of chunks):

```rust
use checksum::Crc32;
let mut h = Crc32::new();
h.update(b"12345");
h.update(b"6789");
assert_eq!(h.finalize(), 0xcbf43926);
```

The incremental hashers are `Crc32`, `Crc32c`, `Adler32`, `Crc64Xz`.

## A note on empty inputs

Not every algorithm checksums an empty input to zero — a classic off-by-one
when porting:

```rust
use checksum::{crc32, adler32};
assert_eq!(crc32(b""),   0x00000000);
assert_eq!(adler32(b""), 0x00000001); // a = 1, b = 0
```

## CLI

With the default `std` feature, `checksum` reads raw bytes from stdin:

```
$ printf '123456789' | checksum
crc32=cbf43926 crc32c=e3069283 adler32=091e01de crc64xz=995dc9bbdf1939fa
$ printf '123456789' | checksum crc32c
e3069283
```

## Guarantees checked by `make verify.checksum`

- **Oracle** — a differential against Go `hash/crc32` (IEEE + Castagnoli),
  `hash/adler32` and `hash/crc64` (ECMA) over structured inputs, all 256 single
  bytes, random inputs, and seeded inputs up to 1 MB that straddle the Adler-32
  `NMAX = 5552` block boundary. `crc32` and `adler32` are additionally
  cross-checked against Python `zlib`.
- **Robustness** — feeding the input in any number of chunks (any sizes,
  including empty, across the NMAX boundary) always equals the one-shot result;
  200k random texts never panic.
- **Documented** — the RevEng check values, the empty-input values, and the
  three CRC polynomials.

Oracle generators: [`research/round43/checksum`](../../research/round43/checksum).

## License

MIT OR Apache-2.0.
