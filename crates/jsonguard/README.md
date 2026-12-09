# jsonguard

Zero-dependency (`no_std` + `alloc`, `forbid(unsafe_code)`) **strict** JSON
parser (RFC 8259) with a **lossless number model** and a detector for JSON that
Go, Python and Node read into *different* values.

## Why

JSON is the lingua franca between services, but the standard libraries disagree
on edge values — and a disagreement between the service that *validates* a
payload and the one that *acts* on it is a real vulnerability. From differential
testing (research/round17) of Go `encoding/json`, Python `json.loads` and Node
`JSON.parse`:

| input                        | Go           | Python      | Node         |
|------------------------------|--------------|-------------|--------------|
| `9007199254740993` (2^53+1)  | `…992` (f64) | **exact**   | `…992` (f64) |
| `100000000000000000001`      | `1e20`       | **exact**   | `…000`       |
| `1e999`                      | **error**    | `Infinity`  | `Infinity`   |
| `NaN` / `Infinity`           | **reject**   | **accept**  | **reject**   |
| `"\ud800"` (lone surrogate)  | `U+FFFD`     | preserved   | preserved    |
| `-0`                         | `-0.0`       | `0`         | `0`          |

A large id or amount that one service reads exactly and another rounds can route
an action to the wrong record; a `NaN` one service rejects and another accepts
splits validation from execution.

## Use

```rust
use jsonguard::{parse, hazards, is_divergent, classify_number, NumberKind, Hazard, Value};

// Strict parse; numbers keep their exact source token (never pre-rounded).
let v = parse(br#"{"id": 100000000000000000001}"#).unwrap();
if let Value::Object(m) = &v {
    if let Value::Number(n) = &m[0].1 {
        assert_eq!(n.raw, "100000000000000000001");      // lossless
        assert_eq!(n.kind, NumberKind::UnsafeInteger);   // Go/Node would round this
    }
}

// Classify a number token directly.
assert_eq!(classify_number(b"9007199254740992"), NumberKind::SafeInteger); // 2^53
assert_eq!(classify_number(b"9007199254740993"), NumberKind::UnsafeInteger);
assert_eq!(classify_number(b"1e999"), NumberKind::Overflow);

// Detect divergence before trusting a document.
assert_eq!(hazards(br#"{"n": 1e999}"#), vec![Hazard::Overflow]);
assert_eq!(hazards(br#"{"n": NaN}"#), vec![Hazard::NanInfinityLiteral]); // Python accepts
assert!(is_divergent(br#"{"id": 9007199254740993}"#));
assert!(!is_divergent(br#"{"ok": true, "n": 0.1}"#));
```

CLI (`std` feature):

```
$ jsonguard parse  '{"n": 1e999}'     # OK: valid JSON (RFC 8259)
$ jsonguard detect '{"n": 1e999}'
HAZARD	Overflow                      # exit 1
```

## Guarantees (`make verify`)

- zero external dependencies, `no_std` + `alloc`, `forbid(unsafe_code)`, builds for `wasm32-unknown-unknown`;
- the number classifier is exact at the 2^53 safe-integer boundary;
- `hazards()` flags exactly the 8 corpus documents the three reference parsers
  read differently, and none of the convergent ones;
- the strict parser's accept/reject matches RFC 8259 on every corpus case, with
  a recursion-depth cap against adversarial nesting.

Scope: general JSON parsers abound (`serde_json`, etc.) and JSONTestSuite covers
conformance; Bishop Fox's "JSON interoperability vulnerabilities" (2017)
documented this divergence class. The point here is a `no_std`, zero-dep tool
that *preserves* numbers losslessly and *detects* the specific values two
services will read differently — a defensive check, not another general parser.
Strings are kept as UTF-16 code units so unpaired surrogates round-trip; the
parser accepts them and the detector warns. Overflow detection is exact via
`f64` parsing.
