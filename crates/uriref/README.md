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

## Python `urljoin` and Go `net/url`

RFC 3986 is not what most programs run. Two modules reproduce the two other
resolvers people meet most, byte for byte:

```rust
use uriref::{python, go};
let base = "http://a/b/c/d;p?q";
// CPython 3.13 urllib.parse.urljoin
assert_eq!(python::urljoin(base, "//h/x/../y").unwrap(), "http://h/x/../y"); // dots kept
assert_eq!(python::urljoin(base, "g//../h").unwrap(), "http://a/b/c/h");    // `//` dropped first
assert_eq!(python::urljoin("s3://bucket/a/b", "c").unwrap(), "c");          // not in uses_relative
// Go 1.24 url.Parse + ResolveReference + String
assert_eq!(go::resolve_reference(base, "a b").unwrap(), "http://a/b/c/a%20b");
assert_eq!(go::resolve_reference(base, "%zz").unwrap_err().to_string(),
           "url.Parse (reference): invalid URL escape");
```

`python::urljoin_step` also says which branch of `urljoin` produced the
answer (unchanged reference, network path, merged path with empty segments
dropped, ...), and `go::parse` exposes `net/url`'s `URL` fields. Both
modules are `no_std` like the rest of the crate.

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

- **join models**: `python::urljoin` and `go::resolve_reference` equal
  CPython 3.13.18 and go1.24.13 on 10,480 recorded pairs each
  (`tests/join_corpus.rs`: hand-picked traps plus random pairs from a grammar
  of bases and references, errors included), and never panic on 300k random
  pairs. `make -C crates/uriref live` resolves fresh random pairs (seed = the
  current hour) with the `python3` and `go` on `PATH` and compares again;
  the last run was 300,000 pairs, 0 mismatches.

Oracle and generator: `research/round41/uriref/` (§5.2 corpus) and
`research/uriref/join/` (join models).
