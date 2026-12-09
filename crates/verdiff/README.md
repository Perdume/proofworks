# verdiff

Zero-dependency (`no_std` + `alloc`, `forbid(unsafe_code)`) detector for version
strings that **SemVer 2.0.0, PEP 440 and Go module semver interpret
differently** — plus a strict SemVer 2.0.0 parser and comparator.

```rust
use verdiff::{is_divergent, accepts, hazards, Ecosystem, Hazard};
assert!(!accepts(Ecosystem::Semver, "1.0"));   // SemVer needs X.Y.Z
assert!( accepts(Ecosystem::Pep440, "1.0"));   // PEP 440 accepts it
assert!(is_divergent("1.0"));
assert!(hazards("1.2.3-1").contains(&Hazard::Pep440PostNotPre)); // pre vs post!
assert!(!is_divergent("1.2.3"));               // portable everywhere
```

## Why

The same string in a manifest, lockfile or tag can be valid in one ecosystem
and invalid in another — or valid in all three but **ordered differently**. A
tool that resolves, pins, compares or audits dependencies across ecosystems
then silently disagrees about which version it is looking at.

Measured against the three reference implementations (research/round25):

| string | SemVer (node-semver) | PEP 440 (packaging) | Go (x/mod/semver) |
|---|---|---|---|
| `1.0` | invalid | `1.0` | `v1.0.0` |
| `01.2.3` | invalid | `1.2.3` | invalid |
| `1.2.3-1` | pre-release (`< 1.2.3`) | **post-release (`> 1.2.3`)** | pre-release |
| `1.2.3+b` | build (ignored) | **local (`> 1.2.3`)** | build (ignored) |
| `1.0.0-alpha.beta` | valid | **invalid** | valid |

## Verified against the references

`accepts()` matches **node-semver**, Python **packaging** and Go
**x/mod/semver** on 1155 version strings (923 acceptance-divergent), and
`compare()` matches node-semver's ordering on 96 pairs — 0 mismatches. A
300k-string robustness fuzz guards against panics.

## API

- `parse(&str) -> Option<Semver>`, `compare(&Semver, &Semver) -> Ordering` —
  strict SemVer 2.0.0 (node-semver leniency: `v` prefix, surrounding whitespace).
- `accepts(Ecosystem, &str) -> bool` — `Semver` / `Pep440` / `Go` validity.
- `hazards(&str) -> Vec<Hazard>`, `is_divergent(&str) -> bool`.

`features = ["std"]` (default) adds a `verdiff` CLI; the library is `no_std`
and builds for `wasm32-unknown-unknown`.
