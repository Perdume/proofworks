# uriref

Zero-dependency [RFC 3986](https://www.rfc-editor.org/rfc/rfc3986) URI
**reference resolution** (§5.2, strict). `#![no_std]` (needs only `alloc`),
`#![forbid(unsafe_code)]`, builds for `wasm32-unknown-unknown`, **zero external
dependencies**.

Resolving a relative reference against a base is what every `<a href>`, HTTP
redirect (`Location:`), and link rewriter does:

```rust
use uriref::{resolve, remove_dot_segments};
let base = "http://a/b/c/d;p?q";
assert_eq!(resolve(base, "g").unwrap(),        "http://a/b/c/g");
assert_eq!(resolve(base, "../../g").unwrap(),  "http://a/g");
assert_eq!(resolve(base, "?y").unwrap(),       "http://a/b/c/d;p?y");
assert_eq!(resolve(base, "//ex.com/x").unwrap(), "http://ex.com/x");
assert_eq!(resolve(base, "").unwrap(),         "http://a/b/c/d;p?q");
assert_eq!(remove_dot_segments("/a/b/../c/./d"), "/a/c/d");
```

The implementation is **purely syntactic** (RFC 3986 §5.2.2 + §5.2.3 + §5.2.4 +
§5.3): it moves components and path segments but never decodes/re-encodes
percent-escapes, lowercases the scheme/host, or validates the authority. It is
**strict** — a reference that carries a scheme keeps it (`http:g` stays
`http:g`), the behaviour RFC 3986 recommends and that Go `net/url` uses.
`parse` exposes the component split; `remove_dot_segments` the §5.2.4 step.

## CLI (`std` feature, on by default)

```
printf 'g\n../../g\n?y\n' | uriref 'http://a/b/c/d;p?q'
# http://a/b/c/g
# http://a/g
# http://a/b/c/d;p?y
```

## Verification

`make verify.uriref` (from the repo root) checks hygiene, the wasm build, and:

- **oracle**: the 42 RFC 3986 §5.4 reference-resolution examples (normal +
  abnormal, authoritative), and a 27816-case differential against Go `net/url`
  `ResolveReference` over authority-ful bases (the subset where `net/url`
  equals the pure §5.2 algorithm), 0 mismatch;
- **robustness**: 2M random texts never panic, `parse`→recompose is the
  identity, and `remove_dot_segments` is an idempotent, dot-segment-free
  projection; absolute references resolve to themselves (dot-normalized).

Oracle and generator: `research/round41/uriref/`.
