# numguard

Zero-dependency (`no_std` + `alloc`, `forbid(unsafe_code)`) **strict**
integer-string parser plus a detector for integer strings that Go, Python, Node
and C parse into *different* values.

## Why

"Parse this field as an integer" (`limit=10`, `?page=2`, an `X-Count` header) runs
in every backend, and the standard parsers disagree in exploitable ways. From
4-way differential testing (research/round19):

| input                       | Go `Atoi` | Python `int()` | Node `parseInt` | C `strtol` |
|-----------------------------|-----------|----------------|-----------------|------------|
| `010`                       | 10        | 10             | 10              | **8** (octal, base 0) |
| `10abc`                     | error     | error          | **10** (truncate)| **10** (truncate) |
| ` 10 `                      | error     | 10             | 10              | 10 |
| `١٢٣` (Arabic-Indic)        | error     | **123**        | NaN             | error |
| `9999999999999999999999`    | error     | **exact**      | `1e22` (float)  | `LONG_MAX` (saturates) |
| `` (empty)                  | error     | error          | `Number("")`=**0** | error |

A validator that reads `parseInt("10abc") = 10` and a backend that rejects
`10abc`, or a Python service that reads `١٢٣` as `123` while a Go gateway sees
garbage — that gap is a numeric input-validation bypass.

## Use

```rust
use numguard::{parse_strict, hazards, is_divergent, Hazard, NumError};

// One canonical answer; rejects anything the parsers read differently.
assert_eq!(parse_strict(b"10"), Ok(10));
assert_eq!(parse_strict(b"-9223372036854775808"), Ok(i64::MIN));
assert_eq!(parse_strict(b"010"), Err(NumError::LeadingZero));
assert_eq!(parse_strict(b"10abc"), Err(NumError::InvalidDigit));
assert_eq!(parse_strict(b"9999999999999999999999"), Err(NumError::Overflow));

// Explain why a string is risky before another layer sees it.
assert_eq!(hazards(b"010"), vec![Hazard::LeadingZeroOctal]);
assert_eq!(hazards("١٢٣".as_bytes()), vec![Hazard::NonAsciiDigit]);
assert_eq!(hazards(b"10abc"), vec![Hazard::TrailingGarbage]);
assert!(hazards(b"42").is_empty());
assert!(is_divergent(b""));  // Number("") == 0, everyone else rejects
```

CLI (`std` feature):

```
$ numguard parse  '010'       # ERROR: LeadingZero   (exit 1)
$ numguard parse  '42'        # 42
$ numguard detect '10abc'
HAZARD	TrailingGarbage          # exit 1
```

## Guarantees (`make verify`)

- zero external dependencies, `no_std` + `alloc`, `forbid(unsafe_code)`, builds for `wasm32-unknown-unknown`;
- `hazards()` flags exactly the 16 corpus strings Go/Python/Node/C read
  differently, and none of the convergent ones;
- 200k random inputs never panic; the strict parser agrees with Rust's own `i64`
  parser on 50k canonical integers.

Scope: every language parses integers (Rust has `str::parse`). The point here is
a `no_std`, zero-dep tool that gives one canonical answer *and* detects the
specific strings two backends will read differently (octal-leading-zero,
Unicode digits, lenient truncation, radix prefixes, overflow, `Number("")==0`) —
a defensive check for the parameter layer above [`qsguard`].
