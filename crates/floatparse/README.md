# floatparse

Zero-dependency (`no_std` + `alloc`, `forbid(unsafe_code)`) **strict**
float-string parser plus a detector for float strings that Go, Python, Node and
C parse into *different* values.

## Why

Parsing a user-supplied decimal (a price, a quantity, a coordinate, a config
value) is everywhere, and the standard parsers disagree. From 4-way differential
testing (research/round20):

| input      | Go `ParseFloat` | Python `float()` | Node `Number` | C `strtod` |
|------------|-----------------|------------------|---------------|------------|
| `0x1p4`    | **16** (hex)    | error            | NaN           | **16** (hex) |
| `inf`      | +Inf            | inf              | **NaN**       | inf        |
| `Infinity` | +Inf            | inf              | Infinity      | inf        |
| `1.5abc`   | error           | error            | NaN           | **1.5** (truncate) |
| `0b101`    | error           | error            | **5**         | 0 (truncate) |
| `1e999`    | **error**       | inf              | Infinity      | inf        |
| `` (empty) | error           | error            | **0**         | error      |

A Go config reader that accepts the hex float `0x1p4` as 16 while Python rejects
it, a `Number("0b101")` that yields 5, a `strtod`/`parseFloat` that truncates
`1.5abc` to 1.5 — each is a place two layers read the same text differently.

## Use

```rust
use floatparse::{parse_strict, hazards, is_divergent, Hazard, FloatError};

// One canonical finite f64; rejects anything read differently.
assert_eq!(parse_strict(b"1.5"), Ok(1.5));
assert_eq!(parse_strict(b"-0.0"), Ok(-0.0));
assert_eq!(parse_strict(b"0x1p4"), Err(FloatError::InvalidSyntax));
assert_eq!(parse_strict(b"inf"), Err(FloatError::InvalidSyntax));
assert_eq!(parse_strict(b"1e999"), Err(FloatError::Overflow));

// Explain why a string is risky.
assert_eq!(hazards(b"0x1p4"), vec![Hazard::HexFloat]);
assert_eq!(hazards(b"0b101"), vec![Hazard::RadixPrefix]);
assert_eq!(hazards(b"1.5abc"), vec![Hazard::TrailingGarbage]);
assert_eq!(hazards(b"inf"), vec![Hazard::InfNan]);
assert!(hazards(b"Infinity").is_empty()); // the one spelling all four accept
assert!(hazards(b"3.14").is_empty());
assert!(is_divergent(b""));               // Number("") == 0
```

CLI (`std` feature):

```
$ floatparse parse  '0x1p4'    # ERROR: InvalidSyntax   (exit 1)
$ floatparse parse  '3.14'     # 3.14
$ floatparse detect '1.5abc'
HAZARD	TrailingGarbage          # exit 1
```

## Guarantees (`make verify`)

- zero external dependencies, `no_std` + `alloc`, `forbid(unsafe_code)`, builds for `wasm32-unknown-unknown`;
- `hazards()` flags exactly the 13 corpus strings Go/Python/Node/C read
  differently, and none of the convergent ones (including the exact `Infinity`);
- 200k random inputs never panic; the strict parser round-trips finite `f64`
  exactly via Rust's own formatter.

Scope: distinct from `floatproof` (shortest-float *formatting* correctness) and
`numguard` (*integer* strings). This is the float-*parsing* divergence layer — a
`no_std`, zero-dep canonical parser plus a defensive divergence detector.
