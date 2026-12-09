# k8squantity-ffi

C ABI and WebAssembly exports for [`k8squantity`](../k8squantity), the
zero-dependency Kubernetes `resource.Quantity` engine that is bit-identical to
apimachinery v0.37.3.

The core crate is `#![forbid(unsafe_code)]`. Exporting a symbol needs
`#[unsafe(no_mangle)]`, so the exports live in this separate crate, and its
only unsafe code turns caller-provided (pointer, length) pairs into slices.

## Build

```
cargo build --release -p k8squantity-ffi                                  # cdylib + staticlib for C
cargo build --release -p k8squantity-ffi --target wasm32-unknown-unknown  # k8squantity_ffi.wasm
```

## Exports

`k8sq_string`, `k8sq_canonical`, `k8sq_describe`, `k8sq_cmp`, `k8sq_add`,
`k8sq_sub`, `k8sq_lint`, plus `k8sq_alloc` / `k8sq_free` for WebAssembly hosts.

Each function takes byte strings as (ptr, len) and writes its result into
(out, cap). The return value is the full result length; if it is larger than
`cap`, nothing usable was written and the caller retries with a bigger buffer.
Negative values are errors:

| code | meaning |
|---|---|
| -1 | `ErrFormatWrong` |
| -2 | `ErrNumeric` |
| -3 | `ErrSuffix` |
| -4 | apimachinery panics on this input |
| -5 | result too large |

## JavaScript

[`js/k8squantity.mjs`](js/k8squantity.mjs) wraps the WebAssembly build:

```js
import { load } from './k8squantity.mjs';
const k = await load(fs.readFileSync('k8squantity_ffi.wasm'));
k.string('1.5Gi');        // '1536Mi'
k.compare('1Gi', '1G');   // 1
k.add('250m', '1.25');    // '1500m'
```

## Tests

`make verify.k8squantity` runs this crate's C ABI tests and, when Node is
installed, replays the oracle-labelled corpora through the WebAssembly build
with [`js/test.mjs`](js/test.mjs).

## License

MIT OR Apache-2.0.
