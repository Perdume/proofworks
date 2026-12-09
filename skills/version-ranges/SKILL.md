---
name: version-ranges
description: Decides which versions a dependency range admits exactly as npm, Cargo, pip and Go read it, by running semverreq (node-semver's own answers), python_requirement_check and verdiff pep440 (Python packaging's own answers), and proofkit check version instead of guessing. Use when writing, reviewing, widening or upgrading a version range in package.json, Cargo.toml, requirements.txt, pyproject.toml or go.mod, when the user asks whether a version satisfies a range ("does 1.3.0-beta satisfy ^1.2.0", "will npm update pick up 0.3.0"), what ^0.2.3, ~1.2, ~=1.4, ==1.2.*, 1.0 or 1.2 - 2.3 allow, whether an environment marker (python_version, sys_platform) applies, whether an installed version is at or past a security fix, why a pre-release is or is not installed, or when a range is copied from one ecosystem to another. Also for Korean requests about 버전 범위, 캐럿과 틸드, 이 버전이 범위에 들어가나, 업그레이드 범위, 프리릴리스.
---

# Version ranges

The same text means different things to different package managers, and none of them
complain when you paste a range from the wrong one:

| written | npm | Cargo | pip |
|---|---|---|---|
| `1.0` | 1.0.x only | `^1.0`: anything below 2.0.0 | invalid |
| `1.2.3` | exactly 1.2.3 | `^1.2.3`: up to 2.0.0 | invalid |
| `~=1.2` | read as `~1.2`: 1.2.x only | invalid | every 1.x from 1.2 |
| `>=1.0, <2.0` | invalid | 1.x | 1.x |
| `>=1.5` with only `2.0.0-rc.1` above 1.5 | installs nothing | installs nothing | installs the pre-release |
| version `1.7.0-1` | pre-release, before 1.7.0 | pre-release, before 1.7.0 | post-release, after 1.7.0 |

Every cell comes from running the tool itself ([reference/ecosystems.md](reference/ecosystems.md)).

**Never decide in your head whether a version is inside a range, and never translate a
range between ecosystems from memory.** Run the tool, then report what it printed.

## Tools, in order of preference

1. **MCP tool `semver_check`** of the proofkit server (`proofkit mcp`; the plugin registers
   it), if it is connected: arguments `range` and `versions` (npm semantics). It returns, per
   version, whether it satisfies the range and why not (`outside_range` or
   `prerelease_excluded`), the range as the comparators npm actually tests (`desugared`), and
   `max_satisfying`. Without an MCP client the same tool runs as
   `proofkit mcp call --summary semver_check '{"range": ..., "versions": [...]}'`.
2. **Command-line tools**, all in the one `proofkit` binary (no dependencies). If it is not
   on `PATH` and `cargo` is, install it:

   ```sh
   cargo install --git https://github.com/Perdume/proofworks proofkit
   ```

   - `proofkit semverreq RANGE VERSION...` prints `VERSION<TAB>true|false` for an **npm**
     range. It gives node-semver's answer on all 9,274 recorded cases
     ([semverreq](https://github.com/Perdume/proofworks/tree/main/crates/semverreq)). An
     invalid range prints nothing on standard output and exits non-zero.
   - `proofkit verdiff VERSION` says how SemVer (npm, Cargo), PEP 440 (pip) and Go read
     **one version string**, and prints a `HAZARD` line when they disagree.
   - `proofkit check version VERSION...` is the same check with an explanation, and
     `--json` for scripts. `proofkit mcp call semver_check` is tool 1 above.
   - Standalone `semverreq` and `verdiff` binaries from an earlier install behave the same.
3. **pip ranges** (`requirements.txt`, `pyproject.toml` `[project]`, `setup.cfg`,
   `Requires-Dist`): the MCP tool **`python_requirement_check`** of the same server, decided
   as Python packaging 26.3 (pip 26.3's copy) decides it. Pass a whole requirement line
   (`requests[socks]>=2.8,<3; python_version < "3.10"`) or just a specifier set (`~=1.4`) as
   `requirement`, the candidate `versions`, and `prereleases: true` for `pip --pre`. It says
   whether the line parses and the fix when not, the range in packaging's notation, why each
   version is out (the specifier, or the pre-release rule) and the one pip picks; with
   `python`, `platform` or `environment` it decides the marker, comparison by comparison.
   On the command line: `proofkit mcp call --summary python_requirement_check '{...}'`, or
   `proofkit verdiff pep440 match|filter|range|compare` for a specifier set alone.
4. **Cargo ranges** have no engine in this repository yet. Use Cargo itself
   (`cargo update -p CRATE --precise VERSION --dry-run`; the exact commands are in
   [reference/ecosystems.md](reference/ecosystems.md#cargo)) and the measured tables there.
   If neither the tool nor a matching table row is available, say that the answer is
   unverified.

## Procedure

### 1. Name the ecosystem that reads the range

| Where the range is | Read by | Notes |
|---|---|---|
| `package.json` `dependencies`, `devDependencies`, `peerDependencies`, `optionalDependencies`; `npm install pkg@RANGE` | npm (node-semver) | `semverreq` |
| `Cargo.toml` `[dependencies]` and friends; `cargo add crate@REQ` | Cargo | bare version = caret; commas join |
| `requirements*.txt`, `pyproject.toml` `[project] dependencies`, `[build-system] requires`, `setup.cfg` `install_requires` | pip / PEP 440 (uv reads the same syntax) | `python_requirement_check`; every clause needs an operator; commas join |
| `pyproject.toml` `[tool.poetry.dependencies]` | Poetry | `^` and `~` like Cargo, but a bare version is **exact** |
| `go.mod` `require` | Go | no ranges: a minimum version, `v` prefix required |

The file settles it: do not ask the user which ecosystem they mean.

### 2. Check that the range parses there

An npm range that does not parse makes `npm install` fail; one written for another ecosystem
may parse and mean something else. Check every range of a `package.json` at once (a range
that parses prints a line for the probe version):

```console
$ python3 -c 'import json; d=json.load(open("package.json")); [print(k, v, sep="\t") for s in ("dependencies", "devDependencies") for k, v in d.get(s, {}).items()]' | while IFS=$'\t' read -r name range; do proofkit semverreq "$range" 0.0.0 2>/dev/null | grep -q . && echo "parses   $name  $range" || echo "INVALID  $name  $range"; done
parses   acme-log  ^0.2.3
parses   acme-http  1.0
parses   acme-schema  ~=3.22
INVALID  acme-ws  >=8.0, <9.0
parses   acme-test  1.2 - 2.3
```

`acme-ws` uses Cargo/pip syntax and breaks the install. "parses" is not "means what the
author meant": step 3 tests what each one admits.

### 3. Test the versions that matter

Give the tool the boundary versions: the lower bound, the highest one the user expects
inside, the first one outside, and any pre-release or odd suffix involved. For `acme-log`:

```console
$ proofkit semverreq '^0.2.3' 0.2.3 0.2.99 0.3.0
0.2.3	true
0.2.99	true
0.3.0	false
```

`semver_check` also prints the comparators npm tests, which is the plainest way to tell the
user what a range means:

```console
$ proofkit mcp call --summary semver_check '{"range": "^0.2.3", "versions": ["0.2.3", "0.2.99", "0.3.0"]}'
`^0.2.3` means `>=0.2.3 <0.3.0-0` in npm. 2 of 3 versions satisfy it; max satisfying: 0.2.99.
```

(`<0.3.0-0` keeps out 0.3.0 and its pre-releases as well.) For a version from a lockfile, an
SBOM or an advisory, test that exact string. For pip, the same boundaries go to
`python_requirement_check`:

```console
$ proofkit mcp call --summary python_requirement_check '{"requirement": "~=1.4", "versions": ["1.4.0", "1.9.2", "2.0.0"]}'
`~=1.4` is ~=1.4 in packaging's normal form, versions [1.4, 2.dev0). Allowed: 2 of 3 versions; pip picks 1.9.2.
```

For Cargo use the commands in [reference/ecosystems.md](reference/ecosystems.md#cargo).

### 4. Report

Name the ecosystem, say what the range admits in plain words (lowest, highest, pre-releases or
not), show the versions you tested with the tool's answers, and for a fix give the new range
and the same versions tested against it. A lockfile decides what is installed today; a
range only decides what the next install or update may choose.

## Traps, each shown by running it

### Caret on 0.x pins the minor, and on 0.0.x the patch

`^0.2.3` stops before 0.3.0 (above), and `^0.0.3` admits only 0.0.3:

```console
$ proofkit semverreq '^0.0.3' 0.0.3 0.0.4
0.0.3	true
0.0.4	false
```

Cargo reads `^0.2.3`, `^0.0.3` and the bare `0.2.3` the same way. To accept 0.3.x the range
itself must change (`^0.3.0`, or `>=0.2.3 <0.4.0` in npm), so "npm update will pick up 0.3.0"
is false for `^0.2.3`.

### Pre-releases stay out unless the range names the same major.minor.patch

```console
$ proofkit semverreq '^1.2.0' 1.9.0 1.3.0-beta.1 2.0.0-rc.1
1.9.0	true
1.3.0-beta.1	false
2.0.0-rc.1	false
$ proofkit semverreq '^1.3.0-beta.1' 1.3.0-beta.2 1.3.0 1.4.0-alpha.1 1.9.0
1.3.0-beta.2	true
1.3.0	true
1.4.0-alpha.1	false
1.9.0	true
```

Naming `1.3.0-beta.1` opts in to pre-releases of 1.3.0 only; `1.4.0-alpha.1` is still out
although it sorts above. Cargo gives the same answers. pip does not: once a specifier names a
pre-release, every pre-release in range is allowed, and when nothing final is in range pip
installs a pre-release
([pip and PEP 440](reference/ecosystems.md#pip-and-pep-440-requirementstxt-pyproject-project)).

### A bare version: npm and Cargo read it differently

```console
$ proofkit semverreq 1.0 1.0.5 1.1.0
1.0.5	true
1.1.0	false
$ proofkit semverreq 1.2.3 1.2.3 1.2.4
1.2.3	true
1.2.4	false
```

In npm, `1.0` is 1.0.x and `1.2.3` is exactly 1.2.3. In `Cargo.toml` the same strings are
`^1.0` and `^1.2.3` (everything below 2.0.0); for an exact pin Cargo needs `=1.2.3`. In
Poetry's `[tool.poetry.dependencies]` a bare `1.2.3` is exact again.

### A pip or Cargo range pasted into package.json

`~=3.22` is pip's "3.22 or any later 3.x". npm accepts it without a word and reads it as
`~3.22`:

```console
$ proofkit semverreq '~=3.22' 3.22.4 3.23.0
3.22.4	true
3.23.0	false
$ proofkit semverreq '>=8.0, <9.0' 8.1.0 2>/dev/null | grep . || echo "npm rejects this range"
npm rejects this range
```

npm joins comparators with a space (`>=8.0.0 <9.0.0`, or `^8.0.0`); Cargo and pip join them with
a comma and reject the space. The full table of which syntax each one takes is in
[reference/ecosystems.md](reference/ecosystems.md#same-range-three-readers).

### A hyphen range with a partial upper bound

```console
$ proofkit semverreq '1.2 - 2.3' 2.3.9 2.4.0
2.3.9	true
2.4.0	false
```

The upper `2.3` means "any 2.3.x", not "up to 2.3.0". Hyphen ranges are npm only.

### "Is this version at or past the fix?" is about ordering, and the suffix decides it

An advisory says "fixed in 1.7.0" and the installed version is `1.7.0-1`. npm's range test
leaves a pre-release out of both sides:

```console
$ proofkit semverreq '<1.7.0' 1.7.0-1
1.7.0-1	false
$ proofkit semverreq '>=1.7.0' 1.7.0-1
1.7.0-1	false
$ proofkit semverreq '>=1.7.0-0 <1.7.0' 1.7.0-1
1.7.0-1	true
```

So for npm and Cargo `1.7.0-1` sorts **before** 1.7.0: it is a pre-release and does not
contain the fix. Python reads the same string as a post-release, **after** 1.7.0:

```console
$ proofkit check version 1.7.0-1
DIVERGENT  version  1.7.0-1
Package ecosystems do not agree on what this version string means.

  who reads what
    SemVer 2.0.0 (node-semver)                     valid
    PEP 440 (Python packaging)                     valid
    Go modules (x/mod/semver, with its v prefix)   valid

  findings
    high    version/pep440-post-not-pre
            A pre-release in SemVer, a post-release in PEP 440

  what it means  (version/pep440-post-not-pre)
    For a version like 1.2.3-1, SemVer sorts it before 1.2.3 and PEP 440 sorts it after.
    "Is this newer than the fixed version?" has opposite answers in the two ecosystems.
```

and pip installs it for `>=1.7.0`. Answer with the ecosystem the version came from, and run
the check on every version string with a suffix before comparing it with a fixed version.

### pip: which digit `~=` lets grow, local builds, post- and pre-releases

`~=1.4` admits every 1.x from 1.4 (above); `~=1.4.0` only 1.4.x. The last number written is
the one that may grow:

```console
$ proofkit mcp call --summary python_requirement_check '{"requirement": "~=1.4.0", "versions": ["1.4.9", "1.5.0"]}'
`~=1.4.0` is ~=1.4.0 in packaging's normal form, versions [1.4.0, 1.5.dev0). Allowed: 1 of 2 versions; pip picks 1.4.9.
$ proofkit verdiff pep440 match '>1.7.0,<2.0' 1.7.0.post1 1.7.1 2.0rc1
1.7.0.post1	no match: excluded by >1.7.0 (accepts (1.7.0[AFTER_POSTS], +inf)); >V does not match V's post-releases or local versions (PEP 440)
1.7.1	match
2.0rc1	no match: excluded by <2.0 (accepts (-inf, 2.0.dev0)); <V does not match pre-releases of V itself unless V is one (PEP 440)
$ proofkit verdiff pep440 match '==1.2' 1.2.0 1.2.0+build.5
1.2.0	match
1.2.0+build.5	match (==V without a local label matches every V+local)
```

When only a pre-release is in range, pip installs it, which npm and Cargo never do:

```console
$ proofkit mcp call --summary python_requirement_check '{"requirement": "acme-schema>=1.5", "versions": ["1.4.0", "2.0.0rc1"]}'
`acme-schema>=1.5` is valid: acme-schema >=1.5, versions [1.5, +inf). Allowed: 1 of 2 versions; pip picks 2.0.0rc1, a pre-release, because no final release matches.
```

### pip: the marker after `;` decides whether the line counts at all

A requirement with a marker is skipped where the marker is false, and markers have traps of
their own (`python_version in "3.10 3.11"` is a substring test that 3.1 passes;
`sys_platform > "a"` is never true; `platform_system == "windows"` never matches `Windows`).
Give the target Python and platform:

```console
$ proofkit mcp call --summary python_requirement_check '{"requirement": "tomli>=1.1; python_version < \"3.11\"", "python": "3.12"}'
`tomli>=1.1; python_version < "3.11"` is valid: tomli >=1.1, versions [1.1, +inf). The marker `python_version < "3.11"` is false here, so pip skips this requirement.
```

### Version strings that only some ecosystems accept

```console
$ proofkit verdiff 1.0
semver=false pep440=true go=true
pep440: 1.0 (is its release)
HAZARD	AcceptanceDiverges
```

`1.0` is a version to pip and Go (as `v1.0.0`) but not a SemVer version, which npm and Cargo
need. `go.mod` needs the `v` (`v1.4.2`, not
`1.4.2`), and a v2+ module needs a `/v2` path; the measured list is in
[reference/ecosystems.md](reference/ecosystems.md#go-modules-gomod).

### Go has no ranges

A `require` line is a minimum, the build uses the highest minimum anyone requires, and
nothing upgrades on its own. In `go get` queries `@v1.2` is the highest v1.2.x but
`@>=v1.5.6` is the **lowest** version that satisfies it
([Go modules reference](https://go.dev/ref/mod#version-queries)).

## Writing or widening a range

- Start from what the user wants to admit, write the range in the ecosystem's syntax, then
  test the old locked version, the target version and the first version that must stay out.
- Two majors in npm: `^1.2.0 || ^2.0.0`. In Cargo and pip there is no `||`: use
  `>=1.2, <3` (Cargo) or `>=1.2,<3` (pip).

  ```console
  $ proofkit semverreq '^1.2.0 || ^2.0.0' 1.9.0 2.5.0 3.0.0
  1.9.0	true
  2.5.0	true
  3.0.0	false
  ```

- To try a pre-release, name it: `^2.0.0-rc.1` admits later 2.0.0 pre-releases, 2.0.0 and
  later 2.x releases, but not pre-releases of 2.1.0 or later. Drop the pre-release from the
  range once the final release is out.
- After changing a range, the lockfile still holds the old version until an install or update
  runs: check it with `npm ls PKG`, `cargo tree -i CRATE`, `pip show PKG` or `go list -m all`.
