# pctguard

Zero-dependency (`no_std` + `alloc`, `forbid(unsafe_code)`) **strict**
percent-decoder (RFC 3986 `%XX`) plus a detector for percent-encoded strings
that Go, Python and Node decode into *different* results.

## Why

Percent-decoding sits on the path-traversal / double-encoding / WAF-bypass
attack surface, and the three standard decoders disagree sharply
(research/round22):

| input      | Python `unquote`   | Node `decodeURIComponent` | Go `QueryUnescape` |
|------------|--------------------|---------------------------|--------------------|
| `%2` / `%` | kept **literal**   | **throws**                | **error**          |
| `%ff`      | `U+FFFD` (replace) | **throws**                | raw byte `0xff`    |
| `%C0%80`   | `U+FFFD`           | **throws**                | raw bytes `c0 80`  |
| `a+b`      | `a+b`              | `a+b`                     | `a b` (**+→space**)|

Python is lenient, Node is strict (throws), Go keeps raw bytes and turns `+`
into a space in query context. A WAF that decodes one way and a backend that
decodes another is exactly how a double-encoded `%252e%252e` or an overlong
`%C0%AF` slips past a filter.

## Use

```rust
use pctguard::{decode_strict, hazards, is_divergent, Hazard, PctError};

// One canonical byte decoding; `+` stays literal; malformed `%` rejected.
assert_eq!(decode_strict(b"%2e%2e%2f"), Ok(b"../".to_vec()));
assert_eq!(decode_strict(b"a+b"), Ok(b"a+b".to_vec()));
assert_eq!(decode_strict(b"%2"), Err(PctError::MalformedPercent));

// Explain why a string is risky before a layer decodes it.
assert_eq!(hazards(b"%2"), vec![Hazard::MalformedPercent]);
assert_eq!(hazards(b"%C0%80"), vec![Hazard::InvalidUtf8]);
assert_eq!(hazards(b"a+b"), vec![Hazard::PlusChar]);
assert!(hazards(b"%2e%2e%2f").is_empty());
assert!(is_divergent(b"%ff")); // Python U+FFFD, Node throws, Go raw 0xff
```

CLI (`std` feature):

```
$ pctguard decode '%2e%2e%2f'   # ../
$ pctguard decode '%2'          # ERROR: MalformedPercent   (exit 1)
$ pctguard detect '%C0%80'
HAZARD	InvalidUtf8                # exit 1
```

## Guarantees (`make verify`)

- zero external dependencies, `no_std` + `alloc`, `forbid(unsafe_code)`, builds for `wasm32-unknown-unknown`;
- `hazards()` flags exactly the 9 corpus strings Go/Python/Node decode
  differently, and none of the convergent ones;
- 200k random inputs never panic, `decode_strict` succeeds exactly when there is
  no malformed `%`, and `%XX`-encoded bytes round-trip.

Scope: part of the input-value parsing toolkit (`qsguard`, `numguard`,
`floatparse`, `hexguard`). The point is a `no_std`, zero-dep canonical decoder
plus a divergence detector for the malformed-`%`, invalid-UTF-8 and `+` gaps
between the three common percent-decoders.
