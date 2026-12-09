# sfield

A zero-dependency [RFC 8941](https://www.rfc-editor.org/rfc/rfc8941) **HTTP
Structured Field Values** parser and serializer — verified against the
**official** [`httpwg/structured-field-tests`](https://github.com/httpwg/structured-field-tests)
conformance suite.

```rust
use sfield::{parse_dictionary, serialize_dictionary, parse_list, serialize_list, BareItem, Member};

// Cache-Status-style dictionary: whitespace is collapsed, the boolean shorthand
// is applied, and a byte sequence round-trips through base64.
let d = parse_dictionary("a=1 ,  b=?1;foo=9, c; x=:aGk=:").unwrap();
assert_eq!(serialize_dictionary(&d).unwrap(), "a=1, b;foo=9, c;x=:aGk=:");

// A list of inner lists with parameters.
let l = parse_list("(\"foo\"; a=1;b=2);lvl=5, (\"bar\" \"baz\");lvl=1").unwrap();
assert_eq!(serialize_list(&l).unwrap(), "(\"foo\";a=1;b=2);lvl=5, (\"bar\" \"baz\");lvl=1");

match &d.entries[0].1 {
    Member::Item(it) => assert_eq!(it.value, BareItem::Integer(1)),
    _ => unreachable!(),
}
```

Structured Fields are the data model behind modern HTTP headers —
`Cache-Status` (RFC 9211), `Priority` (RFC 9218), `Accept-CH` / Client Hints,
and `Signature` / `Signature-Input` (RFC 9421), among others. The grammar has
plenty of subtle corners: the top-level wrapper strips only `SP` while list and
dictionary separators strip full `OWS`; decimals are exact (≤12 integer, ≤3
fractional digits, **no binary floating point**); byte sequences use strict
standard-alphabet base64; and the canonical serialization applies a boolean
shorthand and a last-value-wins rule for duplicate keys. A small slip anywhere
produces a header that another implementation reads differently.

## Why this crate

- **Zero dependencies.** `#![no_std]` + `alloc`, `#![forbid(unsafe_code)]`, no
  external crates, builds for `wasm32-unknown-unknown`. It drops into a proxy,
  a gateway, or a WASM sandbox with no supply-chain surface.
- **Officially verified.** Every build runs the full official
  structured-field-tests suite — 807 cases: 538 that must be rejected, 5
  `can_fail`, and 264 canonical round-trips — with **0 mismatches**. Parse and
  serialize are checked together: because the canonical string is derived from
  the parsed value, every accepted input must re-serialize to it, so a wrong
  parse is caught.
- **Panic-free.** 400k fuzzed inputs never panic, are deterministic, and the
  canonical form is idempotent (parse → serialize → parse yields the identical
  value). Realistic headers parse and serialize at ~2.7 M ops/s on one core.

## Behavior

Faithfully implements parsing (§4.2) and canonical serialization (§4.1) of:

- **Top-level types:** Item, List, Dictionary. The wrapper strips leading and
  trailing `SP` only; list/dictionary members strip `OWS` (SP + HTAB).
- **Bare items:** Integer (≤15 digits), Decimal (exact `i64` thousandths),
  String (printable ASCII, backslash escaping), Token (`sh-token`), Byte
  Sequence (strict standard base64, padding bits must be zero), Boolean.
- **Structure:** parameters (`;key=value`, boolean shorthand `;key`), inner
  lists (`(a b);p`), and dictionaries with the duplicate-key rule
  (`a=1,b=2,a=3` → `a=3, b=2`).

Scope is parse + serialize. Reading field values off an HTTP message and
combining repeated field lines are the caller's job (the suite models combining
as `", "`-joined input).

## CLI

With the default `std` feature:

```
$ sfield dict 'a=1 ,  b=?1;foo=9, c'
a=1, b;foo=9, c
$ sfield item 042
42
$ sfield list '1,,2'
parse error: BareItem        # exit status 1
```

## License

MIT OR Apache-2.0.
