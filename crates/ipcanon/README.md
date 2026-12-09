# ipcanon

Zero-dependency strict IPv4/IPv6 parser and
[RFC 5952](https://www.rfc-editor.org/rfc/rfc5952) **canonical-text** generator.
`#![no_std]` (needs only `alloc`), `#![forbid(unsafe_code)]`, builds for
`wasm32-unknown-unknown`, **zero external dependencies**.

## Why canonical text

One IPv6 address has many spellings — `2001:0DB8::1`, `2001:db8:0:0:0:0:0:1`,
`2001:db8::1` are all equal. RFC 5952 fixes exactly one canonical text:
lowercase hex, no leading zeros, the **longest** run of zero groups (leftmost on
a tie) collapsed to `::`, and the IPv4-mapped block `::ffff:0:0/96` written as a
dotted quad. Anything that logs, de-duplicates, or allow-lists addresses as
*text* needs that one form — otherwise two spellings of one address read as two,
which is an allow-list bypass. Over the test corpus, **13634 of 28285** accepted
spellings were non-canonical.

```rust
use ipcanon::{canonical, is_canonical};
assert_eq!(canonical("2001:0DB8::0001").unwrap(), "2001:db8::1");
assert_eq!(canonical("1:0:0:4:0:0:0:8").unwrap(), "1:0:0:4::8"); // longest run, not leftmost
assert_eq!(canonical("::FFFF:192.168.0.1").unwrap(), "::ffff:192.168.0.1");
assert_eq!(canonical("fe80::0001%eth0").unwrap(), "fe80::1%eth0"); // zone preserved
assert!(!is_canonical("2001:DB8::1"));
```

Parsing is strict and matches CPython's `ipaddress` (and Go `net/netip`): no
leading zeros in IPv4 octets, at most one `::`, no empty groups, embedded IPv4
only in the low 32 bits, and a zone id (`%zone`, RFC 4007) only on IPv6, never
empty. `parse` / `parse_v4` / `parse_v6` return the raw octets; `canonical`,
`canonical_v4`, `canonical_v6` and `is_canonical` handle the text.

## CIDR prefixes

The same crate parses and canonicalizes CIDR prefixes (RFC 4632 / RFC 4291
§2.3), matching `ipaddress.ip_network`:

```rust
use ipcanon::{canonical_prefix, network_of, prefix_contains};
assert_eq!(canonical_prefix("192.168.1.0/24").unwrap(), "192.168.1.0/24");
assert_eq!(canonical_prefix("192.168.1.5/24"), None);          // host bits set (strict)
assert_eq!(network_of("192.168.1.5/24").unwrap(), "192.168.1.0/24"); // masked (lenient)
assert_eq!(canonical_prefix("10.0.0.0/08").unwrap(), "10.0.0.0/8");  // non-canonical length
assert_eq!(prefix_contains("10.0.0.0/8", "10.1.2.3"), Some(true));
```

`parse_prefix` is strict (host bits must be zero); `parse_prefix_lenient` /
`network_of` mask host bits to the network; `prefix_contains` tests membership.
Only `/n` prefix-length and bare-address forms are supported — netmask/hostmask
strings and zone ids on prefixes are out of scope.

## CLI (`std` feature, on by default)

A line with a `/` is treated as a strict CIDR prefix.

```
printf '2001:0DB8::1\n::ffff:192.168.0.1\n10.0.0.0/08\n192.168.1.5/24\n' | ipcanon
# 2001:db8::1
# ::ffff:192.168.0.1
# 10.0.0.0/8
# invalid        (host bits set)
```

## Verification

`make verify.ipcanon` (from the repo root) checks hygiene, the wasm build, and:

- **oracle**: a differential against CPython `ipaddress` (RFC 5952 `.compressed`;
  Go `net/netip` agrees) — 28285 address cases over many spellings per address
  plus invalid inputs `ipaddress` rejects, 0 mismatch; and 17749 `ip_network`
  cases (strict + `strict=False`) with 6002 containment cases, 0 mismatch;
- **robustness**: 2M random texts never panic and canonicalization is an
  idempotent projection; 1M random 16-byte addresses canonicalize and parse
  back exactly;
- **documented**: compression, the mapped dotted-quad rule, and strict parse
  rules.

Oracle and generator: `research/round39/ipcanon/`.
