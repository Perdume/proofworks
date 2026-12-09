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
assert!(hazards("1.2.3-post.1").contains(&Hazard::Pep440PostNotPre));
assert!(!is_divergent("1.2.3"));               // portable everywhere
assert!(!is_divergent("v1.2.3"));              // a Go tag is the same version

let v = verdiff::pep440::parse("1.2.3-rev1").unwrap();
assert!(v.is_postrelease());
assert_eq!(v.to_string(), "1.2.3.post1");      // packaging's normal form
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
| `1.2.3-post.1`, `-rev1`, `-r1` | pre-release (`< 1.2.3`) | **post-release `1.2.3.post1`** | pre-release |
| `1.2.3+b` | build (ignored) | **local (`> 1.2.3`)** | build (ignored) |
| `1.0.0-alpha.beta` | valid | **invalid** | valid |

## Verified against the references

`accepts()` matches **node-semver** 7.8.6, Python **packaging** 26.3 and Go
**x/mod/semver** v0.43.0 on 1176 version strings (921 acceptance-divergent),
`pep440::parse()` prints exactly `str(packaging.version.Version(s))` on all of
them, and `compare()` matches node-semver's ordering on 112 pairs — 0
mismatches. A further 400k random strings were checked against packaging
(research/round25/ver/LOG.txt). A 300k-string robustness fuzz guards against
panics.

## API

- `parse(&str) -> Option<Semver>`, `compare(&Semver, &Semver) -> Ordering` —
  strict SemVer 2.0.0 (node-semver leniency: lowercase `v` prefix, surrounding
  whitespace).
- `pep440::parse(&str) -> Option<Pep440>` — epoch, release, pre (`a`/`b`/`rc`),
  post, dev and local segments as packaging captures them; `is_prerelease`,
  `is_postrelease`, `is_devrelease`, `position()` (before/after its own
  release); `Display` is packaging's normal form.
- `accepts(Ecosystem, &str) -> bool` — `Semver` / `Pep440` / `Go` validity.
  For Go, `v1.2.3` and `1.2.3` both mean the tag `v1.2.3`.
- `hazards(&str) -> Vec<Hazard>`, `is_divergent(&str) -> bool`.

`features = ["std"]` (default) adds a `verdiff` CLI; the library is `no_std`
and builds for `wasm32-unknown-unknown`.
