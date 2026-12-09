# ecfg

Zero-dependency (`no_std` + `alloc`, `forbid(unsafe_code)`) **EditorConfig core**
for Rust: parse `.editorconfig` files, match a target path against their
sections with the full EditorConfig glob dialect, walk the file tree honoring
`root = true`, and resolve the final properties.

```rust
use ecfg::{resolve, EcFile};
let files = [EcFile {
    path: "/p/.editorconfig".into(),
    text: "root=true\n[*.rs]\nindent_style=space\nindent_size=4\n".into(),
}];
let props = resolve("/p/src/main.rs", &files);
// -> indent_style=space, indent_size=4, tab_width=4
```

## Why

Every editor, formatter and language server reads `.editorconfig`, but there is
no `no_std`, zero-dependency Rust core that a `wasm` plugin or an embedded tool
can drop in. `ecfg` is a faithful port of the reference implementation — it
reproduces the EditorConfig **glob** matcher (`*`, `**`, `?`, `[seq]`,
`[!seq]`, `{a,b,c}` braces, `{1..9}` numeric ranges, `/**/`, the escaping
quirks and the dot-less/anchored pattern rules), the **INI** parser (section
headers, comment handling, `root`), and the **property preprocessing**
(`indent_style`/`indent_size`/`tab_width` interplay, value lowercasing).

## Verified against the reference

`ecfg::resolve` is checked against the official EditorConfig **Python core
v0.17.1** on 1099 cases (research/round24): 61 crafted cases covering every
feature, the official `editorconfig-core-test` glob + properties fixtures, and
900 randomly fuzzed configs — 0 mismatches. A 300k-pattern / 40k-config
robustness fuzz guards against panics on malformed input.

## API

- `resolve(target, &[EcFile]) -> Vec<(String, String)>` — final properties;
  only `.editorconfig` files in an ancestor directory of `target` apply, nearest
  wins, stopping at `root = true`.
- `resolve_traced(target, &[EcFile]) -> Resolution` — the same properties, plus
  for each one the file and `[section]` that set it (or `Origin::Derived` for
  `tab_width`/`indent_size` filled in by the preprocessing), the files read
  (nearest first) and the one that said `root = true`. `resolve` is
  `resolve_traced(..).properties`, so both always agree (the corpus test checks
  it on all 1099 cases).
- `matches(config_path, pattern, target) -> bool` — does one section pattern
  match a path (exposed for tooling).
- `EcFile { path, text }`.

`features = ["std"]` (default) adds an `ecfg` CLI that walks the real
filesystem; the library is `no_std` and builds for `wasm32-unknown-unknown`.

## Scope

`ecfg` targets EditorConfig property **resolution** (the glob + properties +
filetree behavior). It mirrors the reference's quirks exactly, including that a
`{`-only (unbalanced) escaped brace is a degenerate pattern; such malformed
sections simply do not match rather than aborting the parse.
