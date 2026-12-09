# checksum

Zero-dependency data checksums for Rust: **CRC-32** (IEEE 802.3), **CRC-32C**
(Castagnoli), **Adler-32** and four **CRC-64**s (XZ/ECMA-182, NVMe, Redis,
Go ISO). The checksums are `#![no_std]`, no `unsafe`, no allocation, no
external crates, and build for `wasm32-unknown-unknown`. The CLI also measures
the **Hamming distance** of any CRC polynomial by data length (`checksum hd`),
and the crate ships measured HD tables for the CRC-64s (below).

These are the integrity checks under everyday formats — CRC-32 in gzip, zlib
and PNG; CRC-32C in iSCSI, SCTP, ext4 and Btrfs; Adler-32 in the zlib stream
header; CRC-64/XZ in `.xz` and Go `crc64.ECMA`; CRC-64/NVME in NVMe end-to-end
protection; CRC-64/REDIS in Redis RDB files; CRC-64/GO-ISO in Go `crc64.ISO`.
Each matches its reference bit for bit:

| function       | reference                             | `"123456789"` check value |
|----------------|---------------------------------------|---------------------------|
| `crc32`        | `zlib.crc32`, Go `crc32.IEEE`         | `0xcbf43926`              |
| `crc32c`       | Go `crc32.Castagnoli`                 | `0xe3069283`              |
| `adler32`      | `zlib.adler32`                        | `0x091e01de`              |
| `crc64_xz`     | Go `crc64.ECMA`, `.xz`                | `0x995dc9bbdf1939fa`      |
| `crc64_nvme`   | CRC-64/NVME (Rocksoft polynomial)     | `0xae8b14860a799888`      |
| `crc64_redis`  | CRC-64/REDIS (Jones polynomial)       | `0xe9c6d914c4b8d9ca`      |
| `crc64_go_iso` | Go `crc64.ISO`                        | `0xb90956c775a41001`      |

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

The incremental hashers are `Crc32`, `Crc32c`, `Adler32`, `Crc64Xz`,
`Crc64Nvme`, `Crc64Redis`, `Crc64GoIso`.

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
$ printf '123456789' | checksum crc64nvme
ae8b14860a799888
```

### Hamming distance: `checksum hd`

A CRC detects every error of fewer than HD bits, and HD falls as the data word
gets longer. `checksum hd` prints, for HD = 3, 4, ..., the longest data word
that keeps that HD, and the undetected error pattern that ends it:

```
$ checksum hd -n 300 crc32
crc32 = 0x04c11db7 (width 32), data words of 1..300 bits
  HD>=3   at least up to 300 bits
  HD>=4   at least up to 300 bits
  HD>=5   at least up to 300 bits
  HD>=6   up to 268 bits; 5 flipped bits at 0,89,117,155,300 go undetected from 269 bits
  HD>=7   up to 171 bits; 6 flipped bits at 0,79,85,123,186,203 go undetected from 172 bits
  ...
  HD>=16  up to 0 bits; 15 flipped bits at 0,1,2,4,5,7,8,10,11,12,16,22,23,26,32 go undetected from 1 bits
  koopman {>=300,>=300,>=300,268,171,91,57,34,21,12,10,10,10,0}
```

The last line is in the notation of Koopman's CRC Zoo. Any polynomial up to 64
bits works (`0x...` in normal form, or a name: `crc32`, `crc32c`, `crc64xz`,
`crc64nvme`, `crc64redis`, `crc64goiso`); `--need H` turns it into a check
(exit 1 unless HD >= H for every length up to `-n`), and `--json` gives one
JSON object per polynomial. Short lengths are settled by enumerating every
data word, longer ones by a meet-in-the-middle search; for the four CRC-64s,
lengths beyond what the CLI can search come from the measured table.

`checksum witness FILE...` checks witness files (an undetected error pattern
`exps=0,a,...,D` must be a multiple of the generator): one division each.

### Measured HD of the CRC-64s

Longest data word (bits) with at least the given HD, from
[`research/checksum-hd`](../../research/checksum-hd/RESULTS.md) (OP-20), which
fills the cells that Koopman's 64-bit table
(https://users.ece.cmu.edu/~koopman/crc/crc64.html, 2019) leaves open or gives
only as a lower bound. `a .. b`: between `a` (exhaustive search) and `b`
(witness). `>= a`: lower bound only. Every upper bound has a witness file.

<!-- table.py begin -->

| HD | XZ / ECMA-182 | Redis / Jones | NVMe | Go ISO |
|---:|---:|---:|---:|---:|
| 3 | 8,589,606,850 | 18,446,744,073,709,551,551 | 18,446,744,073,709,551,551 | 18,446,744,073,709,551,551 |
| 4 | 8,589,606,850 | 1,999,999,936 .. 12,296,205,748 | 3,279,135,603 | <= 18,446,744,073,709,551,551 |
| 5 | 126,701 | 1,626,758 | 3,838,716 | <= 6,082,497 |
| 6 | 126,701 | 76,349 | 142,570 |  |
| 7 | 65,470 | 20,947 | 12,998 |  |
| 8 | 65,470 | 4,938 | <= 12,998 |  |
| 9 | <= 65,470 | 1,676 .. 4,938 | <= 12,998 |  |
| 10 | <= 65,470 | 653 | <= 12,998 |  |
| 11 | <= 65,470 | <= 653 | <= 12,998 |  |
| 12 | <= 65,470 | <= 273 | <= 12,998 |  |
| 13 | <= 65,470 | <= 273 | <= 12,998 |  |
| 14 | <= 65,470 | <= 153 | <= 12,998 |  |
| 15 | <= 65,470 | <= 153 | <= 12,998 |  |
| 16 | <= 65,470 | <= 153 | <= 12,998 |  |
| 17 | <= 65,470 | <= 153 | <= 12,998 |  |

<!-- table.py end -->

## Guarantees checked by `make verify.checksum`

- **Oracle** — a differential against Go `hash/crc32` (IEEE + Castagnoli),
  `hash/adler32` and `hash/crc64` (ECMA, ISO, and the reflected Rocksoft and
  Jones polynomials for NVMe and Redis) over structured inputs, all 256 single
  bytes, random inputs, and seeded inputs up to 1 MB that straddle the
  Adler-32 `NMAX = 5552` block boundary. `crc32` and `adler32` are
  additionally cross-checked against Python `zlib`, the four CRC-64s against a
  Python table-driven CRC built from the RevEng parameters.
- **Robustness** — feeding the input in any number of chunks (any sizes,
  including empty, across the NMAX boundary) always equals the one-shot result;
  200k random texts never panic.
- **Documented** — the RevEng check values, the empty-input values, and the
  CRC polynomials.
- **HD** — `checksum hd` reproduces Koopman's CRC-32 and CRC-32C lists; every
  witness file divides its generator (Python and Rust); the orders of `x`
  behind the HD=3 entries carry prime certificates; the search programs agree
  with brute force, an independent Python search and Koopman's values; the
  tables in this README and in `RESULTS.md` are regenerated from the witness
  files and logs and compared.

Oracle generators: [`research/round43/checksum`](../../research/round43/checksum).

## License

MIT OR Apache-2.0.
