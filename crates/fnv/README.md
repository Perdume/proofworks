# fnv

Zero-dependency **FNV-1 / FNV-1a** hashes in 32, 64 and 128 bits for Rust,
byte-for-byte compatible with Go's [`hash/fnv`](https://pkg.go.dev/hash/fnv).
`#![no_std]`, allocation-free, `#![forbid(unsafe_code)]`, builds for
`wasm32-unknown-unknown`.

FNV is the small, fast, non-cryptographic hash used for hash tables, Bloom
filters, cache keys and content fingerprints. The algorithm is simple; what is
easy to get wrong is the detail: the offset basis and prime for each width,
FNV-1 (multiply, then xor) versus FNV-1a (xor, then multiply), and the byte
order of the 128-bit result. This crate pins all of it to Go's implementation.

| function / type | matches Go |
|---|---|
| `fnv1_32`, `fnv1a_32`, `Fnv32`, `Fnv32a` | `fnv.New32()`, `fnv.New32a()` |
| `fnv1_64`, `fnv1a_64`, `Fnv64`, `Fnv64a` | `fnv.New64()`, `fnv.New64a()` |
| `fnv1_128`, `fnv1a_128`, `Fnv128`, `Fnv128a` | `fnv.New128()`, `fnv.New128a()`; `finish_bytes()` is `Sum(nil)` (16 bytes, big-endian) |

## Usage

```rust
assert_eq!(fnv::fnv1a_32(b"a"), 0xe40c292c);
assert_eq!(fnv::fnv1_64(b"foobar"), 0x340d8765a4dda9c2);
assert_eq!(fnv::fnv1a_128(b""), 0x6c62272e07bb014262b821756295c58d);
```

Incremental hashing gives the same result as one shot, however the input is
split. The 64-bit hashers implement `core::hash::Hasher`, and `FnvBuildHasher`
plugs FNV-1a into a `HashMap`:

```rust
use std::collections::HashMap;
let mut m: HashMap<&str, u32, fnv::FnvBuildHasher> = HashMap::default();
m.insert("k", 1);
```

## CLI

```
$ printf 'hello' | fnv            # FNV-1a, 64-bit (default)
a430d84680aabd0b
$ printf 'hello' | fnv 1 32       # FNV-1, 32-bit
b6fa7167
$ printf 'hello' | fnv 1a 128
e3e1efd54283d94f7081314b599d31b3
```

## Guarantees checked by `make verify.fnv`

- **Oracle**: all six variants against Go `hash/fnv` over 1,825 structured and
  random inputs, hashes carried as hex.
- **Streaming**: 1M random inputs, chunked hashing equals one-shot hashing.
- **Documented values**: offset bases, published test vectors, `Hasher` impl.

Oracle generator: [`research/round49/fnv`](../../research/round49/fnv).
`make verify-full` re-runs it (needs Go).

## License

MIT OR Apache-2.0.
