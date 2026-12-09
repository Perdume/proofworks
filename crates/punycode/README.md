# punycode

Zero-dependency [RFC 3492](https://www.rfc-editor.org/rfc/rfc3492) **Punycode**
(Bootstring) transcoding — the ASCII-compatible encoding behind
Internationalized Domain Names (`xn--`). `#![no_std]` (needs only `alloc`),
`#![forbid(unsafe_code)]`, builds for `wasm32-unknown-unknown`, **zero external
dependencies**.

```rust
use punycode::{encode, decode};
assert_eq!(encode("bücher").unwrap(), "bcher-kva");
assert_eq!(decode("bcher-kva").unwrap(), "bücher");
assert_eq!(decode("ihqwcrb4cv8a8dqg056pqjye").unwrap(), "他们为什么不说中文");
```

`encode`/`decode` are the *transcoding* layer that `punycode.js` and CPython's
`str.encode("punycode")` provide — the step IDNA runs after UTS-46 mapping.
This crate does not itself do the case-folding and validation of full IDNA, and
it omits RFC 3492's optional uppercase/lowercase **case-flag** feature, exactly
like CPython, punycode.js and Go `x/net/idna`: encoding emits lowercase extended
digits and the literal part is preserved verbatim.

## Hardened against hostile input

All Bootstring arithmetic is overflow-checked, so a crafted string yields
`Err(PunyError::Overflow)` instead of a wrong answer or a panic. Decoding also
rejects values that are not Unicode scalars: CPython's codec will happily emit a
**lone surrogate** (legal in a Python `str`, illegal in a domain name or a Rust
`char`), whereas this crate returns `Err(PunyError::InvalidCodePoint)`.
`PunyError` says exactly why a string was rejected (`Overflow`, `BadInput`,
`NonBasicInBasic`, `InvalidCodePoint`).

## CLI (`std` feature, on by default)

```
printf bücher    | punycode enc   # -> bcher-kva
printf bcher-kva | punycode dec   # -> bücher
```

## Verification

`make verify.punycode` (from the repo root) checks hygiene, the wasm build, and:

- **encode** against the CPython `punycode` codec with every case round-trip
  verified (node `punycode.js` agrees), plus RFC 3492 §7.1 pure-script anchors
  (8002 cases, 0 mismatch);
- **decode** against the CPython differential, 14937 cases — including 3068
  strings CPython rejects (we reject them too) and surrogate-producing inputs
  CPython accepts but we reject as non-scalar — 0 mismatch;
- **robustness**: 1M random Unicode strings round-trip; 1M random ASCII texts
  never panic the decoder.

Oracle and generator: `research/round38/punycode/`.
