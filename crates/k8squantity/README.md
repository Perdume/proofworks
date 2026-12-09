# k8squantity

Kubernetes resource quantities (`cpu: 250m`, `memory: 1.5Gi`,
`storage: 10e9`) exactly as the API server handles them: a line-for-line
Rust port of `k8s.io/apimachinery/pkg/api/resource` v0.37.3, checked against
the Go library on 152,072 labeled records with 0 mismatches.

Every non-Go Kubernetes client re-implements quantity parsing, and on the
round-4 probe all three that were measured disagree with the API server in
both directions: the Python client accepts 122 strings the server rejects,
the JavaScript client rejects 612 it accepts (including real values such as
`0.05G`), the Rust `kube_quantity` crate rejects 155. Admission webhooks,
policy engines, cost tools, schedulers and linters written outside Go
therefore validate, compare or sum quantities differently from the cluster.
`k8squantity` gives them the server's answer.

- `no_std` + `alloc`, zero dependencies, `#![forbid(unsafe_code)]`, builds
  for `wasm32-unknown-unknown`.
- Same accept/reject decision and same Go error, same `String()` (including
  the input echoed back verbatim when Go does that), same `Format`, same
  internal representation, same `Value()`, `MilliValue()`, `AsInt64()`,
  `AsApproximateFloat64()` bits, same `Cmp`, `Add`, `Sub`, `Mul`,
  `UnmarshalJSON`.
- Exact arithmetic with a symbolic power of ten: `1e-2147483647` takes a
  few hundred nanoseconds, like `100m`. Parse + `String()` + `Value()` on real manifest
  values: 87 ns per value (apimachinery: 148 ns, same machine).
- A linter for values the server accepts but changes: `1000E` is stored as
  `1`, `1e4294967296` is 1, `+1` is echoed as `+1`, BinarySI caps at 2^63−1
  ([FINDINGS.md](FINDINGS.md)).
- C ABI and a 112 KB WebAssembly build with a JavaScript wrapper
  (`crates/k8squantity-ffi`).

## Use

```rust
use k8squantity::{Format, Quantity};

let q = Quantity::parse("1.5Gi")?;
assert_eq!(q.to_string(), "1536Mi");          // Go's q.String()
assert_eq!(q.format(), Format::BinarySI);
assert_eq!(q.value(), 1_610_612_736);          // Value(): ceil, as Go rounds
assert_eq!(Quantity::parse("100m")?.milli_value(), 100);

// Exact numeric order (Ord), and Go's own Cmp including its panics.
assert!(Quantity::parse("1Gi")? > Quantity::parse("1G")?);

// Sum like the API server does (format rules and output included).
let total = Quantity::parse("250m")?.try_add(&Quantity::parse("1.25")?)?;
assert_eq!(total.to_string(), "1500m");

// Decoding a JSON field: quotes stripped, Unicode spaces trimmed, `null` is 0.
let j = Quantity::from_json(br#"" 2Gi ""#)?;
```

`canonical()` is `CanonicalizeBytes` (what Go would compute without the
echoed input), `decimal_parts()` the exact value as digits and a power of
ten, `apimachinery_cmp()` Go's `Cmp` with its panics, `lint::check()` the
findings for one string.

## CLI

```
k8sq show 1.5Gi 100m 0.05G     String(), format, exact value, Value(), MilliValue()
k8sq canon < values.txt        String() per line
k8sq cmp 1Gi 1G                -1 / 0 / 1
k8sq sum 250m 0.5 1.25         Add() chain
k8sq check 1000E +1 0.1n       findings per value
k8sq lint [-w] manifests/      scan YAML/JSON quantity fields; exit 1 on errors
```

On the 27,839 quantity fields of the realistic corpus (37 Go modules:
Kubernetes, Istio, Cilium, Argo CD, Kueue, Volcano, KubeVirt, ...), `check`
finds 163 values the server rejects (mostly negative tests in those repos),
29 whose `MilliValue()` overflows, 3 echoed non-canonical spellings, 2
rounded to 1n and 1 capped BinarySI value.

## JavaScript / WebAssembly / C

```js
import { load } from './k8squantity.mjs';
const k = await load(fs.readFileSync('k8squantity_ffi.wasm'));
k.string('0.05G');          // '50M'  (@kubernetes/client-node rejects it)
k.describe('1.05m');        // { string: '1050u', value: '1', milliValue: '2', digits: '105', exp10: -5, ... }
k.compare('1Gi', '1G');     // 1
k.lint('1000E');            // [{ code: 'round-trip-changes-value', ... }]
```

Build with `cargo build --release -p k8squantity-ffi --target
wasm32-unknown-unknown`. The same exports (`k8sq_string`, `k8sq_canonical`,
`k8sq_describe`, `k8sq_cmp`, `k8sq_add`, `k8sq_sub`, `k8sq_lint`) are in the
native `cdylib`/`staticlib` for C. The FFI crate is separate because exporting
a symbol needs `#[unsafe(no_mangle)]`; the core crate has no unsafe code.

## What is guaranteed, and how it is checked

For every input, every output listed above equals what apimachinery v0.37.3
returns, or what it would return if it finished (the inf.Dec path on
exponents near 2^31 needs gigabytes; those cases are derived by hand in
`tests/beyond_oracle.rs`). This is a tested claim, not a proof. The test
data (`tests/data`, labels written only by the Go oracle):

| corpus | records | what |
|---|---:|---|
| `realistic` | 781 | unique values of 27,839 quantity fields and `MustParse` literals in 37 Go modules |
| `random-r4` | 2,081 | the round-4 probe corpus, regenerated from its seed |
| `exhaustive4` | 111,150 | every string of length 1..4 over `015.+-eEikKmMGnuT ` |
| `boundary` | 1,980 | precision/overflow/int32 edges, nano rounding, cache rules, findings |
| `fuzz` | 20,000 | structured random quantities |
| `pairs` | 12,024 | `Cmp`, `Add`, `Sub` |
| `mul` | 4,000 | `Mul` |
| `json` | 56 | `UnmarshalJSON` tokens (quotes, `null`, Unicode spaces, invalid UTF-8) |

Plus: round trip and canonical fixed point on every accepted record (117
records change value on re-parse; all are F1/F3 cases and all are flagged by
the linter), exact total order checked against an independent comparator on
200,000 pairs, and the WebAssembly build replaying 135,992 labels from
JavaScript.

`make verify` (no Go needed) replays all of it. `make verify-full` builds the
pinned oracle, regenerates and re-labels every corpus (must reproduce
`tests/data` byte for byte) and checks 200,000 fresh quantities and 50,000
fresh pairs from a seed that is not checked in.

## Layout

- `src/quantity.rs` — `ParseQuantity`, `CanonicalizeBytes`, `Cmp`, `Add`,
  `Sub`, `Mul`, `Value`; `src/dec.rs` — the `inf.Dec` subset; `src/gomath.rs`
  — apimachinery's int64 helpers; `src/nat.rs` — base-10^9 integers with a
  symbolic power of ten; `src/lint.rs` — findings.
- `research/k8squantity/` — Go oracle (`oracle/`), corpus generator and
  labeler, realistic-corpus extractor with per-value provenance.
