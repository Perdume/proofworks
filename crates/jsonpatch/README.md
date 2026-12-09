# jsonpatch

A zero-dependency [RFC 6902](https://www.rfc-editor.org/rfc/rfc6902) **JSON
Patch** and [RFC 7386](https://www.rfc-editor.org/rfc/rfc7386) **JSON Merge
Patch** engine, with [RFC 6901](https://www.rfc-editor.org/rfc/rfc6901) **JSON
Pointer** resolution over a self-contained
[RFC 8259](https://www.rfc-editor.org/rfc/rfc8259) JSON parser — verified
against the official
[`json-patch-tests`](https://github.com/json-patch/json-patch-tests) suite and
the npm `json-merge-patch` reference.

```rust
use jsonpatch::{parse, patch_str, merge_patch_str};

// RFC 6902 JSON Patch: an explicit sequence of operations.
let doc = r#"{"foo":{"bar":"baz"},"qux":{}}"#;
let p   = r#"[{"op":"move","from":"/foo/bar","path":"/qux/bar"}]"#;
assert_eq!(patch_str(doc, p).unwrap(), parse(r#"{"foo":{},"qux":{"bar":"baz"}}"#).unwrap());

// RFC 7386 JSON Merge Patch: an overlay document; null removes a key.
let merged = merge_patch_str(r#"{"a":"b","c":{"d":"e","f":"g"}}"#, r#"{"a":"z","c":{"f":null}}"#).unwrap();
assert_eq!(merged, parse(r#"{"a":"z","c":{"d":"e"}}"#).unwrap());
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
  `json-patch-tests` suite (108 cases, 74 success + 34 error) and an RFC 7386
  merge-patch oracle (the RFC Appendix A table plus 4000 cases differential
  against the npm `json-merge-patch` reference) — **0 mismatches**.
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
- **JSON Merge Patch (RFC 7386):** a recursive overlay — a `null` member removes
  a key, nested objects merge, and a non-object patch (including an array)
  replaces the target wholesale. Merge patch never fails.

## CLI

With the default `std` feature:

```
$ jsonpatch patch '{"foo":["bar","baz"]}' '[{"op":"add","path":"/foo/1","value":"qux"}]'
{"foo":["bar","qux","baz"]}
$ jsonpatch merge '{"a":"b","c":{"d":"e","f":"g"}}' '{"a":"z","c":{"f":null}}'
{"a":"z","c":{"d":"e"}}
$ jsonpatch patch '{"a":1}' '[{"op":"test","path":"/a","value":2}]'
patch error: TestFailed        # exit status 1
```

## License

MIT OR Apache-2.0.
