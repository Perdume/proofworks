# jsonpatch

A zero-dependency [RFC 6902](https://www.rfc-editor.org/rfc/rfc6902) **JSON
Patch** engine, with [RFC 6901](https://www.rfc-editor.org/rfc/rfc6901) **JSON
Pointer** resolution over a self-contained
[RFC 8259](https://www.rfc-editor.org/rfc/rfc8259) JSON parser — verified
against the official
[`json-patch-tests`](https://github.com/json-patch/json-patch-tests) suite.

```rust
use jsonpatch::{parse, patch_str};

let doc = r#"{"foo":{"bar":"baz"},"qux":{}}"#;
let p   = r#"[{"op":"move","from":"/foo/bar","path":"/qux/bar"}]"#;
let out = patch_str(doc, p).unwrap();
assert_eq!(out, parse(r#"{"foo":{},"qux":{"bar":"baz"}}"#).unwrap());
```

JSON Patch is the standard way to express a sequence of changes to a JSON
document — used by Kubernetes, configuration tooling, and HTTP `PATCH` APIs. The
subtle part is not the happy path but the **error boundary**: `add` must not
create missing parents, array indices have strict rules, `replace`/`remove`/
`test` require an existing target, and `test` compares values structurally. Two
implementations that disagree on those corners corrupt documents silently.

## Why this crate

- **Zero dependencies.** `#![no_std]` + `alloc`, `#![forbid(unsafe_code)]`, no
  external crates (its own JSON parser included), builds for
  `wasm32-unknown-unknown`. It drops into a config pipeline, an edge worker, or
  a WASM sandbox with no supply-chain surface.
- **Officially verified.** Every build runs the cross-implementation
  `json-patch-tests` suite: 108 cases (74 success, 34 error), each applied and
  deep-compared (order-independent for objects) — **0 mismatches**.
- **Panic-free.** 500k random texts never panic the parser and serialize
  round-trips; 300k random patches on random documents never panic, and every
  successful result re-serializes to valid JSON.

## Behavior

- **JSON (RFC 8259):** full value model with surrogate-pair string escapes;
  numbers in the `f64` interop range; object members keep insertion order;
  equality is order-independent for objects.
- **JSON Pointer (RFC 6901):** `""` is the whole document; two-stage unescape
  (`~1` → `/`, then `~0` → `~`); array index `0 | [1-9][0-9]* | -` with leading
  zeros rejected.
- **JSON Patch (RFC 6902):** `add` (parent must exist; array insert/shift; `-`
  appends), `remove` / `replace` / `test` (target must pre-exist), `move`
  (remove-then-add; `from` must not be a proper prefix of `path`), `copy`.
  Operations apply in order and the patch fails atomically on the first error;
  foreign operation members are ignored per §4.

## CLI

With the default `std` feature:

```
$ jsonpatch '{"foo":["bar","baz"]}' '[{"op":"add","path":"/foo/1","value":"qux"}]'
{"foo":["bar","qux","baz"]}
$ jsonpatch '{"a":1}' '[{"op":"test","path":"/a","value":2}]'
patch error: TestFailed        # exit status 1
```

## License

MIT OR Apache-2.0.
