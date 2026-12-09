# Version ranges in npm, Cargo, pip and Go, as the tools read them

Every table between `oracle` markers below is generated, not written by hand:
[research/version-ranges/oracle.py](https://github.com/Perdume/proofworks/blob/main/research/version-ranges/oracle.py)
feeds the same range strings to the real tools and writes what they answered. Tools used for
the tables in this file: node-semver 7.8.6 (the library npm resolves ranges with), cargo
1.97.0 resolving against a local registry, pip 26.3 installing from a local index of test
wheels with packaging 26.3 alongside, and go 1.24.7 parsing `go.mod`. Re-run it with
`python3 research/version-ranges/oracle.py --check` from the repository root (it needs node,
cargo, go and network access to npm and PyPI the first time).

Facts that only documentation gives link to it (checked 2026-12-09).

## Same range, three readers

Each cell lists the candidates that the ecosystem accepts for that range, in the order given.
"installs X" is added when the version the installer actually picks is not the last one
listed. npm is `semver.satisfies` and `maxSatisfying`; Cargo is `cargo generate-lockfile`
with one registry crate per (range, version) pair, and again with all candidates to see what
it locks; pip is `SpecifierSet.filter()` over all candidates and `pip install --dry-run` from
an index holding exactly those candidates. Candidates are written in SemVer spelling; pip
reads them as PEP 440 (`2.0.0-rc.1` is `2.0.0rc1`, `1.7.0-1` is `1.7.0.post1`).

<!-- oracle:matrix -->
| range | candidates | npm | Cargo | pip |
|---|---|---|---|---|
| `^0.2.3` | 0.2.3 0.2.9 0.3.0 | 0.2.3, 0.2.9 | 0.2.3, 0.2.9 | invalid |
| `^0.0.3` | 0.0.3 0.0.4 | 0.0.3 | 0.0.3 | invalid |
| `^1.2.0` | 1.2.0 1.3.0-beta.1 1.9.0 2.0.0 | 1.2.0, 1.9.0 | 1.2.0, 1.9.0 | invalid |
| `1.0` | 1.0.0 1.0.5 1.1.0 1.9.0 2.0.0 | 1.0.0, 1.0.5 | 1.0.0, 1.0.5, 1.1.0, 1.9.0 | invalid |
| `0.2` | 0.2.0 0.2.9 0.3.0 | 0.2.0, 0.2.9 | 0.2.0, 0.2.9 | invalid |
| `1.2.3` | 1.2.3 1.2.4 1.9.0 2.0.0 | 1.2.3 | 1.2.3, 1.2.4, 1.9.0 | invalid |
| `0.2.3` | 0.2.3 0.2.4 0.3.0 | 0.2.3 | 0.2.3, 0.2.4 | invalid |
| `^1.2` | 1.2.0 1.9.0 2.0.0 | 1.2.0, 1.9.0 | 1.2.0, 1.9.0 | invalid |
| `~1.2` | 1.2.0 1.2.9 1.3.0 1.9.0 | 1.2.0, 1.2.9 | 1.2.0, 1.2.9 | invalid |
| `~1.2.3` | 1.2.3 1.2.9 1.3.0 | 1.2.3, 1.2.9 | 1.2.3, 1.2.9 | invalid |
| `~=1.2` | 1.2.0 1.3.0 1.9.0 2.0.0 | 1.2.0 | invalid | 1.2.0, 1.3.0, 1.9.0 |
| `~=1.2.3` | 1.2.3 1.2.9 1.3.0 | 1.2.3, 1.2.9 | invalid | 1.2.3, 1.2.9 |
| `>=1.0, <2.0` | 1.0.0 1.9.0 2.0.0 | invalid | 1.0.0, 1.9.0 | 1.0.0, 1.9.0 |
| `>=1.0 <2.0` | 1.0.0 1.9.0 2.0.0 | 1.0.0, 1.9.0 | invalid | invalid |
| `<1.0.0 \|\| >=2.0.0` | 0.9.0 1.5.0 2.0.0 | 0.9.0, 2.0.0 | invalid | invalid |
| `>=1.2, <3` | 1.9.0 2.5.0 3.0.0 | invalid | 1.9.0, 2.5.0 | 1.9.0, 2.5.0 |
| `*` | 1.0.0 2.0.0-rc.1 | 1.0.0 | 1.0.0 | invalid |
| `>=1.0.0` | 1.0.0 1.9.0 2.0.0-rc.1 | 1.0.0, 1.9.0 | 1.0.0, 1.9.0 | 1.0.0, 1.9.0 |
| `>=1.5` | 1.0.0 2.0.0-rc.1 | none | none | 2.0.0-rc.1 |
| `<2.0.0` | 1.9.0 2.0.0-rc.1 | 1.9.0 | 1.9.0 | 1.9.0 |
| `>=1.2.3-beta.1` | 1.2.3-beta.2 1.2.3 1.2.4-alpha 1.3.0 | 1.2.3-beta.2, 1.2.3, 1.3.0 | 1.2.3-beta.2, 1.2.3, 1.3.0 | 1.2.3-beta.2, 1.2.3, 1.2.4-alpha, 1.3.0 |
| `^1.3.0-beta.1` | 1.3.0-beta.2 1.3.0 1.4.0-alpha.1 1.9.0 | 1.3.0-beta.2, 1.3.0, 1.9.0 | 1.3.0-beta.2, 1.3.0, 1.9.0 | invalid |
| `^2.0.0-rc.1` | 2.0.0-rc.2 2.0.0 2.1.0-beta.1 2.5.0 3.0.0 | 2.0.0-rc.2, 2.0.0, 2.5.0 | 2.0.0-rc.2, 2.0.0, 2.5.0 | invalid |
| `>1.7.0` | 1.7.0 1.7.0-post.1 1.7.1 | 1.7.1 | 1.7.1 | 1.7.1 |
| `>=1.7.0` | 1.6.0 1.7.0-1 | none | none | 1.7.0-1 |
| `1.2 - 2.3` | 1.2.0 2.3.9 2.4.0 | 1.2.0, 2.3.9 | invalid | invalid |
| `1.x` | 1.0.0 1.9.0 2.0.0 | 1.0.0, 1.9.0 | 1.0.0, 1.9.0 | invalid |
| `1.2.*` | 1.2.0 1.2.9 1.3.0 | 1.2.0, 1.2.9 | 1.2.0, 1.2.9 | invalid |
| `==1.2.*` | 1.2.0 1.2.9 1.3.0 | 1.2.0, 1.2.9 | invalid | 1.2.0, 1.2.9 |
| `=1.2` | 1.2.0 1.2.9 1.3.0 | 1.2.0, 1.2.9 | 1.2.0, 1.2.9 | invalid |
| `==1.2` | 1.2.0 1.2.0+build.5 1.2.1 | 1.2.0, 1.2.0+build.5, 1.2.1 | invalid | 1.2.0, 1.2.0+build.5 |
| `v1.2.3` | 1.2.3 1.2.4 | 1.2.3 | invalid | invalid |
| `0` | 0.0.1 0.9.0 1.0.0 | 0.0.1, 0.9.0 | 0.0.1, 0.9.0 | invalid |
| `^0.0` | 0.0.1 0.0.9 0.1.0 | 0.0.1, 0.0.9 | 0.0.1, 0.0.9 | invalid |
<!-- /oracle -->

Read across a row before copying a range from one manifest to another. The rows that most
often hurt:

- `1.0` and `1.2.3`: npm reads a bare version as an x-range or an exact version; Cargo reads
  it as a caret requirement; pip refuses it.
- `~=1.2`: pip allows every 1.x from 1.2 on; npm silently reads it as `~1.2` (1.2.x only).
- `>=1.0, <2.0` versus `>=1.0 <2.0`: the comma joins requirements in Cargo and pip and is an
  error in npm; the space joins them in npm and is an error in the other two.
- `>=1.5` with only `2.0.0-rc.1` above it: npm and Cargo install nothing, pip installs the
  pre-release.
- `>=1.7.0` against `1.7.0-1`: npm and Cargo say no (a pre-release of 1.7.0), pip says yes (a
  post-release of 1.7.0).

## What each tool actually tests

npm compares against a comparator set (`new Range(r).range`); the `-0` upper bounds keep
pre-releases of the next version out. Cargo's column is how cargo prints the requirement in
its "failed to select a version" error, which is the quickest way to see that a bare `1.0` is
`^1.0` to Cargo.

<!-- oracle:forms -->
| range | npm tests | Cargo shows it as | pip normalizes to |
|---|---|---|---|
| `^0.2.3` | `>=0.2.3 <0.3.0-0` | `^0.2.3` | invalid |
| `^0.0.3` | `>=0.0.3 <0.0.4-0` | `^0.0.3` | invalid |
| `^1.2.0` | `>=1.2.0 <2.0.0-0` | `^1.2.0` | invalid |
| `1.0` | `>=1.0.0 <1.1.0-0` | `^1.0` | invalid |
| `0.2` | `>=0.2.0 <0.3.0-0` | `^0.2` | invalid |
| `1.2.3` | `1.2.3` | `^1.2.3` | invalid |
| `0.2.3` | `0.2.3` | `^0.2.3` | invalid |
| `^1.2` | `>=1.2.0 <2.0.0-0` | `^1.2` | invalid |
| `~1.2` | `>=1.2.0 <1.3.0-0` | `~1.2` | invalid |
| `~1.2.3` | `>=1.2.3 <1.3.0-0` | `~1.2.3` | invalid |
| `~=1.2` | `>=1.2.0 <1.3.0-0` | invalid | `~=1.2` |
| `~=1.2.3` | `>=1.2.3 <1.3.0-0` | invalid | `~=1.2.3` |
| `>=1.0, <2.0` | invalid | `>=1.0, <2.0` | `<2.0,>=1.0` |
| `>=1.0 <2.0` | `>=1.0.0 <2.0.0-0` | invalid | invalid |
| `<1.0.0 \|\| >=2.0.0` | `<1.0.0||>=2.0.0` | invalid | invalid |
| `>=1.2, <3` | invalid | `>=1.2, <3` | `<3,>=1.2` |
| `*` | `*` | `*` | invalid |
| `>=1.0.0` | `>=1.0.0` | `>=1.0.0` | `>=1.0.0` |
| `>=1.5` | `>=1.5.0` | `>=1.5` | `>=1.5` |
| `<2.0.0` | `<2.0.0` | `<2.0.0` | `<2.0.0` |
| `>=1.2.3-beta.1` | `>=1.2.3-beta.1` | `>=1.2.3-beta.1` | `>=1.2.3-beta.1` |
| `^1.3.0-beta.1` | `>=1.3.0-beta.1 <2.0.0-0` | `^1.3.0-beta.1` | invalid |
| `^2.0.0-rc.1` | `>=2.0.0-rc.1 <3.0.0-0` | `^2.0.0-rc.1` | invalid |
| `>1.7.0` | `>1.7.0` | `>1.7.0` | `>1.7.0` |
| `>=1.7.0` | `>=1.7.0` | `>=1.7.0` | `>=1.7.0` |
| `1.2 - 2.3` | `>=1.2.0 <2.4.0-0` | invalid | invalid |
| `1.x` | `>=1.0.0 <2.0.0-0` | `1.*` | invalid |
| `1.2.*` | `>=1.2.0 <1.3.0-0` | `1.2.*` | invalid |
| `==1.2.*` | `>=1.2.0 <1.3.0-0` | invalid | `==1.2.*` |
| `=1.2` | `>=1.2.0 <1.3.0-0` | `=1.2` | invalid |
| `==1.2` | `>=1.2.0 <1.3.0-0` | invalid | `==1.2` |
| `v1.2.3` | `1.2.3` | invalid | invalid |
| `0` | `<1.0.0-0` | `^0` | invalid |
| `^0.0` | `<0.1.0-0` | `^0.0` | invalid |
<!-- /oracle -->

## Cargo

Cargo's rules ([Specifying dependencies](https://doc.rust-lang.org/cargo/reference/specifying-dependencies.html)):

- A bare version is a caret requirement: `"1.2.3"` is `>=1.2.3, <2.0.0`, `"0.2.3"` is
  `>=0.2.3, <0.3.0`, `"0.0.3"` is `>=0.0.3, <0.0.4`
  ([default requirements](https://doc.rust-lang.org/cargo/reference/specifying-dependencies.html#default-requirements)).
  For exactly one version write `"=1.2.3"`.
- `~1.2.3` and `~1.2` allow patch updates only; `~1` allows minor updates. `1.*` and `1.2.*`
  are wildcards. `=1.2` is `>=1.2.0, <1.3.0` (a partial `=` is a range, see the table).
- Several requirements are joined with commas: `">=1.2, <1.5"`. There is no `||` and no
  hyphen range.
- Pre-releases are excluded unless the requirement names one
  ([pre-releases](https://doc.rust-lang.org/cargo/reference/specifying-dependencies.html#pre-releases));
  in the table cargo behaves like npm here.
- crates.io refuses a bare `*` requirement in a published crate.

Cargo's parse errors for the strings other ecosystems accept:

<!-- oracle:cargo-messages -->
| cargo says about | message |
|---|---|
| `~=1.2` | unexpected character '=' while parsing major version number |
| `~=1.2.3` | unexpected character '=' while parsing major version number |
| `>=1.0 <2.0` | expected comma after minor version number, found '<' |
| `<1.0.0 \|\| >=2.0.0` | expected comma after patch version number, found '\|' |
| `1.2 - 2.3` | expected comma after minor version number, found '-' |
| `==1.2.*` | unexpected character '=' while parsing major version number |
| `==1.2` | unexpected character '=' while parsing major version number |
| `v1.2.3` | unexpected character 'v' while parsing major version number |
<!-- /oracle -->

**Checking a version against a requirement in a real project.** Cargo has no "does this
version satisfy" command, but `cargo update --precise` refuses a version outside the
requirement and names the requirement as cargo read it. It needs the registry index (network
or a warm cache); `--dry-run` leaves `Cargo.lock` alone:

```sh
# Cargo.toml has foo = "1.0"; the registry has foo 1.0.5, 1.9.0, 1.10.0-beta.1 and 2.0.0
cargo update -p foo --precise 2.0.0 --dry-run
# error: failed to select a version for the requirement `foo = "^1.0"`
# candidate versions found which didn't match: 2.0.0
cargo update -p foo --precise 1.0.5 --dry-run
#  Downgrading foo v1.9.0 -> v1.0.5
# warning: not updating lockfile due to dry run
```

For a pre-release outside the requirement cargo adds a hint
(`if you are looking for the prerelease package it needs to be specified explicitly`).
`cargo tree -i <crate>` shows which version is locked now and who requires it.

## pip and PEP 440 (requirements.txt, pyproject `[project]`)

The specifier rules are in the
[version specifiers specification](https://packaging.python.org/en/latest/specifications/version-specifiers/):

- Every clause needs an operator: `==`, `!=`, `<=`, `>=`, `<`, `>`, `~=`, `===`. Clauses are
  joined with commas. A bare `1.0`, `^1.2`, `~1.2`, `1.x` and `*` are invalid (see the
  matrix).
- `~=1.4.5` is `>=1.4.5, ==1.4.*` and `~=1.4` is `>=1.4, ==1.*`
  ([compatible release](https://packaging.python.org/en/latest/specifications/version-specifiers/#compatible-release)):
  the last component given is the one that may grow, so `~=1.4` allows 1.9 and `~=1.4.0`
  does not. `~=1` is invalid.
- `==1.2.*` is a prefix match; `==1.2` matches `1.2.0` and also local builds such as
  `1.2.0+build.5`, which pip then prefers (matrix row `==1.2`).
- `>1.7.0` does not match post-releases of 1.7.0 such as `1.7.0.post1`, and `<2.0` does not
  match pre-releases of 2.0
  ([exclusive ordered comparison](https://packaging.python.org/en/latest/specifications/version-specifiers/#exclusive-ordered-comparison)).
- `1.2.3-1`, `1.2.3-post.1`, `-rev1` and `-r1` are post-releases (after 1.2.3); in SemVer the
  same strings are pre-releases (before 1.2.3). `verdiff` or `proofkit check version` flags
  them.

**Pre-releases, measured.** pip skips pre-releases when a final release also matches, takes
them when the specifier itself names a pre-release (then every pre-release in range is
allowed, unlike npm and Cargo, see `>=1.2.3-beta.1` in the matrix), and installs one when it is
the only thing in range (`>=1.5` row; pip's own
[pre-release documentation](https://pip.pypa.io/en/latest/cli/pip_install/#pre-release-versions)
does not describe this case). `--pre` allows them everywhere.

**`packaging`'s `contains()` is not "what pip installs".** In packaging 26.3,
`SpecifierSet.contains()` accepted a pre-release that `filter()` and pip leave out when a
final release also matches:

<!-- oracle:contains -->
| range | candidates | `SpecifierSet.contains()` | `SpecifierSet.filter()` and pip |
|---|---|---|---|
| `>=1.0.0` | 1.0.0 1.9.0 2.0.0rc1 | 1.0.0, 1.9.0, 2.0.0-rc.1 | 1.0.0, 1.9.0 |
<!-- /oracle -->

`python_requirement_check` (and `proofkit verdiff pep440 filter`) answer "which of these versions would
pip take" with `filter()`'s semantics, without Python. In Python, use `filter()` on the whole
candidate list (or ask pip itself with `pip install --dry-run --report -`):

```sh
python3 - <<'EOF'
try:
    from packaging.specifiers import SpecifierSet
except ImportError:  # pip vendors packaging, possibly an older release
    from pip._vendor.packaging.specifiers import SpecifierSet
print(list(SpecifierSet(">=1.0.0").filter(["1.0.0", "1.9.0", "2.0.0rc1"])))
EOF
```

`pip index versions <package>` lists what the index offers.

**Other Python tools read the same strings differently:**

- uv uses PEP 440 specifiers but its own pre-release strategy: by default it prefers stable
  versions and falls back to a pre-release only when every stable candidate is rejected
  ([uv: pre-release handling](https://docs.astral.sh/uv/concepts/resolution/#pre-release-handling)).
- Poetry's `[tool.poetry.dependencies]` accepts `^` and `~` with Cargo-like meanings
  (`^0.2.3` is `>=0.2.3 <0.3.0`), but a bare `1.2.3` there is **exact**, not caret
  ([Poetry: dependency specification](https://python-poetry.org/docs/dependency-specification/#caret-requirements)).
  `[project] dependencies` must be PEP 508 strings, where `^` and `~` are invalid.

## Go modules (go.mod)

Go has no version ranges. A `require` line names a **minimum** version, and the build uses the
highest minimum that any module in the graph requires (minimal version selection), never
something newer on its own
([go.mod require](https://go.dev/ref/mod#go-mod-file-require),
[MVS](https://go.dev/ref/mod#minimal-version-selection)). What `go` 1.24.7 does with version
spellings in a `require` line:

<!-- oracle:go -->
| `require example.com/m ...` | go reads it as |
|---|---|
| `v1.2.3` | `v1.2.3` |
| `1.2.3` | error: version "1.2.3" invalid: must be of the form v1.2.3 |
| `v1.2` | `v1.2.0` |
| `v1.2.3-beta.1` | `v1.2.3-beta.1` |
| `v1.2.3+build.5` | `v1.2.3` |
| `>=v1.2.3` | error: version ">=v1.2.3" invalid: must be of the form v1.2.3 |
| `^v1.2.3` | error: version "^v1.2.3" invalid: must be of the form v1.2.3 |
| `v2.0.0` | error: version "v2.0.0" invalid: should be v0 or v1, not v2 |
| `v2.0.0+incompatible` | `v2.0.0+incompatible` |
| `V1.2.3` | error: version "V1.2.3" invalid: must be of the form v1.2.3 |
| `v01.2.3` | error: version "v01.2.3" invalid: must be of the form v1.2.3 |
<!-- /oracle -->

- From v2 on, the module path carries the major version (`example.com/m/v2`); `+incompatible`
  marks a v2+ version of a module without a `go.mod`
  ([major version suffixes](https://go.dev/ref/mod#major-version-suffixes)).
- Range-like syntax exists only in `go get` / `go list -m` queries: `@v1.2` is the highest
  v1.2.x, and a comparison such as `@>=v1.5.6` picks the **lowest** version that satisfies
  it (`<` and `<=` pick the highest)
  ([version queries](https://go.dev/ref/mod#version-queries)), the opposite of what npm, Cargo
  and pip pick for `>=`.
