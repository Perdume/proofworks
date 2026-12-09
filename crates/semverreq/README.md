# semverreq

Zero-dependency, npm-compatible semver **range** matcher — `satisfies(version,
range)` exactly as [node-semver], the npm reference.

`#![no_std]` (uses `alloc`), no external dependencies, `#![forbid(unsafe_code)]`,
builds for `wasm32-unknown-unknown`.

## Why

Cargo's `semver` crate implements Cargo's *own* `VersionReq` semantics. It
cannot even parse most npm range grammar — `||` unions, `1.2.3 - 2.3.4` hyphen
ranges, `1.x` / `1.2.*` x-ranges — and where the surface overlaps (`^`, `~`) the
prerelease rules differ. So a Rust tool that has to reason about **npm** ranges
(an SBOM reader, a registry mirror, a monorepo policy linter, a `package.json`
auditor) needs npm semantics, and no `no_std`, zero-dependency crate provided
them.

```rust
use semverreq::satisfies;

assert!( satisfies("0.2.5", "^0.2.3"));
assert!(!satisfies("0.3.0", "^0.2.3"));   // caret on 0.x pins the minor
assert!( satisfies("1.5.0", "1.2.3 - 2.3.4"));
assert!( satisfies("2.0.0", "1.0.0 || 2.0.0"));
assert!( satisfies("1.2.3", "1.x"));

// node's prerelease rule: a prerelease only satisfies a range when a
// comparator pins the same major.minor.patch.
assert!(!satisfies("1.2.3-alpha", "^1.2.0"));
assert!( satisfies("1.2.3-alpha.2", "^1.2.3-alpha.1"));
assert!(!satisfies("1.2.4-alpha", "^1.2.3-alpha.1"));
```

## API

* `satisfies(version, range) -> bool` — the npm `satisfies`. Invalid version or
  range → `false`.
* `valid_range(range) -> bool` — does the range parse (the strings node accepts)?
* `Version::parse(&str) -> Option<Version>` — a strict SemVer 2.0.0 version, as
  node's `new SemVer(v)` reads it (surrounding whitespace trimmed, one `v`
  prefix, at most 256 characters, components at most 2^53 − 1). `Version` is
  `Ord` (node's `compare`; build metadata ignored) and `Display` prints node's
  `version` string (`v1.2.3-rc.1+b5` → `1.2.3-rc.1`).
* `Range::parse(&str) -> Option<Range>` + `Range::test(&Version)` — parse once,
  test many versions. `Display` prints node's `new Range(r).range`: the range
  desugared into primitive comparators (`^0.2.3` → `>=0.2.3 <0.3.0-0`,
  `1.2 - 2` → `>=1.2.0 <3.0.0-0`, `*` → empty string).
* `Range::test_comparators(&Version)` — the comparators alone, without node's
  prerelease rule: `test_comparators(v) && !test(v)` says a prerelease was
  excluded only by that rule (`1.3.0-beta` against `^1.2.0`).

A `semverreq` CLI (feature `std`) prints `<version>\t<satisfies>` per version.

## Verification

`make verify` (from the repo root: `make verify.semverreq`), no network:

* **hygiene** — `no_std`, `forbid(unsafe_code)`, zero dependencies, wasm build;
* **oracle** — `valid_range` + `satisfies` equal [node-semver] on 9274 cases
  (crafted edge cases + fuzz over npm's full range grammar; 1509 satisfied);
* **printing and ordering** — `Range`'s `Display` equals node's `range` on 3088
  ranges (including `v`/`=` prefixes, build metadata, whitespace and invalid
  forms), `Version`'s `Display` on 51 versions, `Ord` on 1764 pairs, and the
  max-by-`Ord` of satisfying versions node's `maxSatisfying` on 2983 pools;
* **robustness** — 200k random `(version, range)` pairs never panic and are
  deterministic; an invalid range is never satisfied.

The corpora are regenerated from node-semver by `research/round27/ver/gen.py`
and `desugar.js` (`make verify-full` re-derives it with the pinned `semver` 7.8.6 and fails on
any byte difference; see research/ORACLES.md).

## Scope

The full npm range grammar: comparator sets (space = AND), `||` unions, `^`/`~`,
`x`/`X`/`*` x-ranges, `a - b` hyphen ranges, and the `includePrerelease=false`
(default) prerelease rule. Cargo-`VersionReq` semantics and `coerce()` are out of
scope.

[node-semver]: https://github.com/npm/node-semver
