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

## PEP 440 specifiers (`verdiff::pep440`)

`SpecifierSet` reads `>=1.0,!=1.3.*,<2`, `~=1.4.2`, `==1.*`, `===foo` exactly
as Python **packaging 26.3** does — the version **pip 26.3** vendors — and
`compare` is PEP 440 ordering:

```rust
use verdiff::pep440::{compare, parse, SpecifierSet};
let s = SpecifierSet::parse("~=1.4.2, !=1.4.5").unwrap();
assert_eq!(s.to_string(), "!=1.4.5,~=1.4.2");          // str(SpecifierSet)
assert!(s.contains("1.4.9", None));
assert!(!s.contains("1.5.0", None));                     // ~=1.4.2 is <1.5.dev0
assert!(!s.contains("1.4.5+cu121", None));               // != also excludes locals
assert_eq!(s.filter(["1.4.2", "1.4.6rc1", "1.4.8"], None), ["1.4.2", "1.4.8"]);
assert!(SpecifierSet::parse(">=2,<1").unwrap().is_unsatisfiable());
assert!(compare(&parse("1.0.post1").unwrap(), &parse("1.0+local").unwrap()).is_gt());
```

The rules models most often get wrong, each checked against packaging:

| specifier | matches | does not match | rule |
|---|---|---|---|
| `~=1.4` | `1.9`, `1.4.7` | `2.0`, `2.0a1` | `>=1.4,==1.*` — only the last number given may grow |
| `~=1.4.2` | `1.4.9` | `1.5.0` | `>=1.4.2,==1.4.*` |
| `==1.0` | `1.0.0`, `1.0+cu121` | `1.0.post1` | without a local label, `==` matches every local version |
| `==1.0+cu121` | `1.0+cu121` | `1.0`, `1.0+cu118` | with one, only that label |
| `!=1.0` | `1.0.post1` | `1.0+cu121` | and `!=` excludes them all |
| `>1.0` | `1.0.1` | `1.0.post1`, `1.0+l` | `>V` skips V's post-releases and local versions |
| `<2.0` | `1.9.post1` | `2.0rc1`, `2.0.dev0` | `<V` skips V's own pre-releases unless V is one |
| `==1.4.*` | `1.4`, `1.4.0rc1`, `1.4.post2` | `1.40` | prefix match on release numbers, any suffix |
| `>=1.0` | `1.1a1` on its own | `1.1a1` next to a final `1.0` in `filter()` | a pre-release is picked only when no final release matches, unless the set names one (`>=1.1a1`) or `prereleases=True` |
| `===1.0` | `1.0` | `1.0.0`, `v1.0`, `1.0+l` | string equality, ignoring case (`===FOO` matches `foo`); no version rules |

`contains(v, None)` admits a lone pre-release (packaging >= 26.0; 25.x and
older, e.g. pip 24.0's vendored 21.3, refused it); `filter(vs, None)` applies
the "only if no final release" rule an installer uses. `prereleases`
`Some(true)` / `Some(false)` is `prereleases=True` / `False`, and
`SpecifierSet::with_prereleases` is the constructor argument. `check()` says
which specifier excluded a version and whether only the pre-release policy
decided; `Specifier::rule()` names the PEP 440 rule involved.

`ranges()` is the set's intersection as packaging computes it, printed in
packaging's own notation: `[1.4.2, 1.5.dev0)`, and two points between
versions — `V[AFTER_LOCALS]` (above `V` and every `V+local`, below
`V.post0`: the top of `<=V`/`==V`, the bottom of `!=V`'s upper half) and
`V[AFTER_POSTS]` (above every `V.postN`: the bottom of `>V`).

```console
$ verdiff pep440 match '~=1.4.2,!=1.4.5' 1.4.9 1.5.0 1.4.5+cu121 1.4.6rc1
1.4.9	match
1.5.0	no match: excluded by ~=1.4.2 (accepts [1.4.2, 1.5.dev0)); ~=X.Y.Z means >=X.Y.Z and ==X.Y.* (only the last release number may grow)
1.4.5+cu121	no match: excluded by !=1.4.5 (accepts (-inf, 1.4.5) | (1.4.5[AFTER_LOCALS], +inf)); !=V without a local label also excludes every V+local
1.4.6rc1	match (pre-release: an installer takes it only when no final release matches, or with --pre)
$ verdiff pep440 filter '>=1.0' 0.9 1.0 1.1a1 1.2
1.0
1.2
$ verdiff pep440 range '>=1.0a1,<1.0' --no-pre
normalized: <1.0,>=1.0a1
accepts: (empty)
...
satisfiable: no, no version can match
$ verdiff pep440 compare 1.0.post1 1.0+local
1.0.post1 > 1.0+local
```

`--json` prints one object per line. Exit status: 0 all match / something
kept / satisfiable, 1 otherwise or invalid input, 2 usage error.

**Verified**: parse, `str()`, `prereleases`, `is_unsatisfiable()` (three
policies) and the intersected ranges on 4,326 specifier sets (713 invalid);
`contains()` on 68,343 set/version pairs and `filter()` on 3,609 candidate
lists, each under `prereleases=None/True/False`; `Specifier.contains()` on
11,931; ordering on 13,600 pairs — 0 mismatches
(research/verdiff/specifiers, `make oracle-drift.verdiff` re-derives it). A
further 58,370 sets / 925,172 pairs (`gen.py --fuzz 60000 7`) also matched.

**Known difference**: packaging 26.1–26.3 accepts `~=` specifiers whose
`post`/`preview` label is spelled with `ſ`, `ı` or `İ` (its `~=` regex
case-folds them) and then raises `AssertionError` in `contains()` — pip 26.3
crashes with a traceback on `pip download 'pip~=26.3.poſt0'`. `verdiff`
rejects them (`SpecifierError::NonAsciiLabel`);
research/verdiff/specifiers/FINDINGS.md. `===` compares with Rust's Unicode
lowercase where packaging uses Python's `str.lower()` (same for ASCII).

## PEP 508 requirements and markers (`verdiff::pep508`)

`Requirement::parse` reads a dependency line (`requirements.txt`,
`pyproject.toml` `dependencies`, a wheel's `Requires-Dist`) and
`Marker::evaluate` decides its environment marker, both exactly as
**packaging 26.3** does:

```rust
use verdiff::pep508::{Environment, Marker, Requirement};
let r = Requirement::parse("Requests[socks] >=2.8, <3 ; python_version < '3.10'").unwrap();
assert_eq!(r.canonical_name(), "requests");
assert_eq!(r.specifier.to_string(), "<3,>=2.8");
assert_eq!(r.to_string(), "Requests[socks]<3,>=2.8; python_version < \"3.10\"");
let env = Environment::from_pairs(&[("python_version", "3.9")]);
assert_eq!(r.marker.as_ref().unwrap().evaluate(&env), Ok(true));
// `in` is a substring test, and strings never compare with < or >.
let m = Marker::parse("python_version in '3.10 3.11'").unwrap();
assert_eq!(m.evaluate(&Environment::from_pairs(&[("python_version", "3.1")])), Ok(true));
let m = Marker::parse("sys_platform > 'a'").unwrap();
assert_eq!(m.evaluate(&Environment::from_pairs(&[("sys_platform", "linux")])), Ok(false));
assert!(Requirement::parse("requests >=2 <3").is_err());   // no comma
```

The rules that decide a marker comparison:

| comparison | how packaging compares it |
|---|---|
| `python_version`, `python_full_version`, `implementation_version`, `platform_release` against a value that makes a valid specifier | PEP 440 (`python_version >= "3.8"` is the specifier `>=3.8`, pre-releases allowed) |
| the same variables otherwise, and every other variable | as strings: `==` / `!=` exact, `<` and `>` always false, `<=` and `>=` mean `==`, `~=` and `===` raise |
| `in`, `not in` | substring test, for every variable: `"3.1"` is in `"3.10 3.11"` |
| `extra` | both sides normalized as package names (`extra == "Socks_Proxy"` is `socks-proxy`) |
| a variable the environment lacks | raises (`UndefinedEnvironmentName`) |

`Marker::trace` returns every comparison with the rule that decided it (`How`)
and its result; pip evaluates a requirement's marker once per extra it was
asked for (and once with `extra = ""`).

**Verified** (`tests/pep508.rs`, research/verdiff/pep508): `Requirement()`
verdict, name, extras, URL, `str(specifier)`, `str(marker)` and `str()` on
7,977 strings (5,414 valid; 4,836 of them real `Requires-Dist` lines of the
2,000 most-downloaded PyPI projects); `Marker()` parse, `str()` and
`evaluate()` on 5,972 markers in 16 environments, 55,056 evaluations, errors
included — 0 mismatches. A further 160,000 random and mutated strings
(`gen.py --fuzz`) also matched. Three corners are not modelled and are
refused instead (`ParseError::unsupported`): `\N{NAME}` escapes, lone
surrogates, and `ſ`/`ı`/`İ` in `~=` labels (see the module documentation).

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
panics, and a time test guards the inputs that once took the square of their
size (a long number after `1.2.3-`, `a`, `.post` or `.dev`; thousands of `!=`
specifiers in one set; many value-to-value marker comparisons): twice the
input must take less than three times as long.

## API

- `parse(&str) -> Option<Semver>`, `compare(&Semver, &Semver) -> Ordering` —
  strict SemVer 2.0.0 (node-semver leniency: lowercase `v` prefix, surrounding
  whitespace).
- `pep440::parse(&str) -> Option<Pep440>` — epoch, release, pre (`a`/`b`/`rc`),
  post, dev and local segments as packaging captures them; `is_prerelease`,
  `is_postrelease`, `is_devrelease`, `position()` (before/after its own
  release); `Display` is packaging's normal form.
- `accepts(Ecosystem, &str) -> bool` — `Semver` / `Pep440` / `Go` validity
  (PEP 440 strips Python's Unicode whitespace, as packaging does).
  For Go, `v1.2.3` and `1.2.3` both mean the tag `v1.2.3`.
- `hazards(&str) -> Vec<Hazard>`, `is_divergent(&str) -> bool`.

- `pep440::compare(&Pep440, &Pep440) -> Ordering` — PEP 440 order.
- `pep508::Requirement::parse(&str)` (`name`, `extras`, `specifier`, `url`,
  `marker`, `canonical_name`, `Display`); `pep508::Marker::parse`,
  `evaluate`, `trace`, `variables`; `pep508::Environment`;
  `pep508::canonicalize_name`.
- `pep440::SpecifierSet::parse(&str)`, `contains`, `filter`, `check`,
  `is_unsatisfiable`, `prereleases`, `ranges`, `with_prereleases`, `Display`;
  `pep440::Specifier` (one specifier, its `ranges()` and `rule()`).

`features = ["std"]` (default) adds a `verdiff` CLI (`verdiff VERSION`,
`verdiff pep440 match|filter|range|compare`); the library is `no_std` and
builds for `wasm32-unknown-unknown`.
