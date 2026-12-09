# wheeltags

Zero-dependency (`no_std` + `alloc`, `forbid(unsafe_code)`, wasm32) answer to
**"does this Python wheel install here, and if not, why not?"**, exactly as
pip 26.3 decides it, without Python.

- reads wheel file names like `packaging.utils.parse_wheel_filename`
  (PEP 440 version, build tag, compressed tag sets such as
  `manylinux_2_17_x86_64.manylinux2014_x86_64`);
- builds the ordered tag list pip uses on a given machine: CPython, PyPy,
  GraalPy; debug and free-threaded (`3.13t`) builds; Linux glibc/musl
  version and architecture (manylinux, musllinux), macOS version and
  architecture (arm64, x86_64, universal2), Windows, iOS, Android;
- builds the different list behind `pip download --platform …
  --python-version … --implementation … --abi …`;
- says why a wheel is rejected (glibc too old, arm64 Python and an x86_64
  wheel, abi3 on free-threaded CPython, pip's literal `--platform`, …) and
  which of several wheels pip installs.

```console
$ wheeltags check numpy-2.3.5-cp312-cp312-manylinux_2_27_x86_64.manylinux_2_28_x86_64.whl --python 3.12 --platform manylinux2014_x86_64
numpy-2.3.5-cp312-cp312-manylinux_2_27_x86_64.manylinux_2_28_x86_64.whl: no
  glibc_too_old: manylinux_2_27_x86_64 needs glibc 2.27 or newer; this system has glibc 2.17
  glibc_too_old: manylinux_2_28_x86_64 needs glibc 2.28 or newer; this system has glibc 2.17
```

## Why

Which wheel pip takes is decided by a list of a few hundred to a few thousand
tags that `packaging.tags` builds from the interpreter and the machine. People
and AI assistants guess at it and get it wrong. Every row below is what pip
26.3 actually does (tests/data, checked by `make verify`):

| question | common guess | pip 26.3 |
|---|---|---|
| `manylinux_2_28` wheel on CentOS/RHEL 7 (glibc 2.17)? | "manylinux runs everywhere" | no: needs glibc ≥ 2.28 |
| `manylinux` wheel on Alpine (musl)? | yes | no: musllinux only, and the other way round |
| `macosx_10_13_x86_64` wheel, arm64 Python on Apple silicon? | yes (Rosetta) | no: arm64 and universal2 only |
| `macosx_14_2_arm64` wheel on macOS 15? | yes | **never**: from macOS 11 on pip only accepts `X_0` tags |
| `cp311-abi3` wheel on CPython 3.14t? | yes, abi3 is forward compatible | no: free-threaded builds take `cp314t`, `abi3t` or pure Python |
| `cp312-none-any` on CPython 3.13? | yes | no: exactly 3.12 (`py3-none-any` is the portable one) |
| `py312-none-any` on 3.11? | yes | no: `py312` means 3.12 or newer |
| `pip download --platform manylinux_2_31_x86_64` gets a `manylinux_2_28` wheel? | yes, a glibc 2.31 machine would | **no**: pip takes the tag literally; add `--platform manylinux_2_28_x86_64` |
| `--platform manylinux2014_x86_64` gets a `manylinux_2_12_x86_64` wheel? | yes | no: it widens to the aliases `manylinux2010_x86_64` and `manylinux1_x86_64` only |
| `--implementation pp --python-version 3.10` gets `pp310-pypy310_pp73` wheels? | yes | no: without `--abi`, pip uses the ABI of the Python running pip (`cp313`) |
| `--implementation cpython`? | same as `cp` | no: taken literally, only `py3-none-any` wheels match |
| `--platform ios_11_0_arm64_iphoneos` (or `android_15_…`, `macosx_10_3_x86_64`)? | no iOS wheel is found | pip 26.3 widens it to nothing and silently uses **the platforms of the machine running pip** (Linux wheels on a Linux host) |
| `torch-2.9.1` vs `torch-2.9.1+cpu`, same tags? | either | `+cpu`: a local version sorts above its public version |

## Command line

```console
$ wheeltags check numpy-2.3.5-cp313-cp313-macosx_10_13_x86_64.whl numpy-2.3.5-cp313-cp313-macosx_14_0_arm64.whl numpy-2.3.5-cp313-cp313-macosx_11_0_arm64.whl --python 3.13 --platform macosx_13_0_arm64
numpy-2.3.5-cp313-cp313-macosx_10_13_x86_64.whl: no
  macos_arch: macosx_10_13_x86_64: an arm64 Python (Apple silicon) loads only arm64 and universal2 wheels; x86_64 needs an x86_64 Python, e.g. under Rosetta 2
numpy-2.3.5-cp313-cp313-macosx_14_0_arm64.whl: no
  macos_too_old: macosx_14_0_arm64 needs macOS 14.0 or newer; this is macOS 13.0
numpy-2.3.5-cp313-cp313-macosx_11_0_arm64.whl: yes, as cp313-cp313-macosx_11_0_arm64 (#5 of 567 accepted tags)

$ wheeltags check cryptography-46.0.3-cp311-abi3-manylinux_2_34_x86_64.whl cryptography-46.0.3-cp314-cp314t-manylinux_2_34_x86_64.whl --python 3.14t --platform manylinux_2_39_x86_64
cryptography-46.0.3-cp311-abi3-manylinux_2_34_x86_64.whl: no
  abi3_free_threaded: cp311-abi3: the stable ABI (abi3) does not load on free-threaded CPython 3.14t; it needs a cp314t, abi3t or pure-Python wheel
cryptography-46.0.3-cp314-cp314t-manylinux_2_34_x86_64.whl: yes, as cp314-cp314t-manylinux_2_34_x86_64 (#7 of 1226 accepted tags)

$ wheeltags check numpy-2.3.5-cp312-cp312-manylinux_2_27_x86_64.manylinux_2_28_x86_64.whl --pip --python 3.12 --platform manylinux_2_31_x86_64
numpy-2.3.5-cp312-cp312-manylinux_2_27_x86_64.manylinux_2_28_x86_64.whl: no
  pip_literal: pip takes --platform manylinux_2_31_x86_64 literally and does not accept manylinux_2_27_x86_64, which a real Linux x86_64, glibc 2.31 machine accepts (pip widens only manylinux2014/2010, macosx, ios and android tags); add --platform manylinux_2_27_x86_64
  pip_literal: pip takes --platform manylinux_2_31_x86_64 literally and does not accept manylinux_2_28_x86_64, which a real Linux x86_64, glibc 2.31 machine accepts (pip widens only manylinux2014/2010, macosx, ios and android tags); add --platform manylinux_2_28_x86_64

$ wheeltags select torch-2.9.1-cp312-cp312-manylinux_2_28_x86_64.whl torch-2.9.1+cpu-cp312-cp312-manylinux_2_28_x86_64.whl torch-2.10.0rc1-cp312-cp312-manylinux_2_28_x86_64.whl torch-2.9.1-cp312-cp312-win_amd64.whl --python 3.12 --platform manylinux_2_35_x86_64
torch: torch-2.9.1+cpu-cp312-cp312-manylinux_2_28_x86_64.whl (as cp312-cp312-manylinux_2_28_x86_64, #9 of 960)
  torch-2.9.1-cp312-cp312-manylinux_2_28_x86_64.whl: lower version (2.9.1 < 2.9.1+cpu)
  torch-2.10.0rc1-cp312-cp312-manylinux_2_28_x86_64.whl: pre-release 2.10.0rc1 skipped because a final release installs (--pre allows it)
  torch-2.9.1-cp312-cp312-win_amd64.whl: not installable: win_amd64 is a Windows wheel; this is Linux x86_64, glibc 2.35

$ wheeltags tags --python 3.12 --platform win_amd64 --limit 3
cp312-cp312-win_amd64
cp312-abi3-win_amd64
cp312-none-win_amd64
```

Commands: `check` (exit 1 if any wheel does not install), `select` (per
project), `tags`, `parse`. Wheel names come from the arguments (paths are fine)
or, one per line, from standard input (`ls dist | wheeltags check --python 3.12
--platform win_amd64`). `--json` prints JSON Lines in the repository's shared
shape ([CLI.md](../../CLI.md)): one object per wheel (per project for `select`,
one for `tags`) that starts with `input` (as given), `ok` (installs / parses /
a wheel is chosen) and `findings` (`wheeltags/glibc-too-old`, …, severity
`high`; `parse` notes are `low`), followed by the command's own fields (`file`,
`installable`, `tag`, `rank`, `of`, `reasons`, …). Exit status 0/1/2 (findings /
usage), `--help`, `--version`.

```console
$ wheeltags check --json --python 3.12 --platform manylinux2014_x86_64 dist/numpy-2.3.0-cp312-cp312-manylinux_2_28_x86_64.whl
{"input":"dist/numpy-2.3.0-cp312-cp312-manylinux_2_28_x86_64.whl","ok":false,"findings":[{"rule":"wheeltags/glibc-too-old","severity":"high","message":"manylinux_2_28_x86_64 needs glibc 2.28 or newer; this system has glibc 2.17","tags":["cp312-cp312-manylinux_2_28_x86_64"]}],"file":"numpy-2.3.0-cp312-cp312-manylinux_2_28_x86_64.whl","installable":false,"reasons":[{"code":"glibc_too_old","message":"manylinux_2_28_x86_64 needs glibc 2.28 or newer; this system has glibc 2.17","tags":["cp312-cp312-manylinux_2_28_x86_64"]}]}
```

The environment:

| option | meaning |
|---|---|
| `--python 3.12` | interpreter version; `3.13t` free-threaded, `3.12d` debug |
| `--impl cp` | `cp` (default), `pp` (PyPy, ABI `pypy<XY>_pp73` unless `--abi`), `graalpy`, … |
| `--platform TAG` | the machine, as the newest platform tag it accepts: `manylinux_2_28_x86_64` (glibc 2.28), `manylinux2014_aarch64` (glibc 2.17), `musllinux_1_2_x86_64` (musl 1.2), `linux_armv7l` (C library unknown), `macosx_14_0_arm64` (an arm64 Python on macOS 14), `win_amd64`, `win32`, `win_arm64`, `ios_17_0_arm64_iphoneos`, `android_24_arm64_v8a` |
| `--abi ABI` | ABIs to use instead of the interpreter's (repeatable) |
| `--pip` | read `--python`, `--impl`, `--abi`, `--platform` (repeatable) the way `pip download/install` reads `--python-version`, `--implementation`, `--abi`, `--platform` |
| `--host-python 3.13` | with `--pip`: the Python that runs pip (pip uses its ABI when `--abi` is missing) |

The glibc version of a Linux machine is the first line of `ldd --version`; the
architecture of a Python is `python3 -c 'import sysconfig;
print(sysconfig.get_platform())'` (a 32-bit Python on a 64-bit system is
`i686` or `armv8l`, not `x86_64` or `aarch64`).

## Library

```rust
use wheeltags::{parse_wheel_name, Checker, Environment, Machine, Python, Target, Verdict};

let env = Environment {
    python: Python::parse("3.13t", "cp").unwrap(),
    abis: None,
    machine: Machine::from_tag("macosx_14_0_arm64"),
};
let checker = Checker::new(Target::Machine(env));
let wheel = parse_wheel_name("foo-1.0-cp38-abi3-macosx_11_0_arm64.whl").unwrap();
match checker.check(&wheel) {
    Verdict::Installable { tag, priority, .. } => println!("{tag} at {priority}"),
    Verdict::NotInstallable { reasons } => assert_eq!(reasons[0].code, "abi3_free_threaded"),
}
```

`Checker::tags()` is the full ordered list; `select(&wheels, &checker,
allow_prereleases)` is pip's choice; `PipTarget` is the `--platform` mode;
`platform::{mac_platforms, linux_platforms, ios_platforms, android_platforms}`
and `env::{cpython_tags, generic_tags, compatible_tags}` are the packaging
functions one by one.

## Verified against the references

Oracles: Python **packaging 26.3** and **pip 26.3** (which vendors packaging
26.3), pinned in `research/wheeltags/requirements.txt`. `research/wheeltags/gen.py`
writes `tests/data/*.tsv`; `make oracle-drift.wheeltags` re-derives them and
fails on any byte difference.

| check | cases | result |
|---|---|---|
| `parse_wheel_filename`: 2,935 real wheel names from 79 popular PyPI projects, crafted edge cases (Unicode names, whitespace around versions, build tags with line feeds, unsorted and empty compressed sets) and 2,500 mutations | 5,483 names (4,437 valid) | same name, version, build and tag set, same error kind |
| `Version`: normal form and ordering | 1,472 strings (1,327 valid), every pair | identical |
| Machine platform lists (`_linux_platforms`, `mac_platforms`, `ios_platforms`, `android_platforms`) | 373 machines, 5,521 tags | identical, in order |
| Native tag lists (`cpython_tags`/`generic_tags` + `compatible_tags`) for CPython 2.7–3.15 incl. debug and free-threaded, PyPy, GraalPy, explicit ABIs | 525 environments, 225,141 tags | identical, in order (count, FNV-1a hash, first, last) |
| `pip ... get_supported(version, platforms, impl, abis)` | 322 option sets, 79,494 tags | identical, in order |
| Priority of every distinct tag string on PyPI (above) in 25 machines and 9 `--platform` option sets | 79,424 verdicts (1,302 installable) | pip's priority; every rejection on a real machine has a specific reason |
| `pip install --dry-run --only-binary=:all: --no-index --find-links DIR` with generated wheels | 38 scenarios | `select()` picks the same file |

The Unicode predicates CPython applies to file names (`str.isalnum`,
`isidentifier`, `isspace`, `isdecimal`, `lower`) are generated from CPython
3.13 into `src/unicode.rs` by the same script.

## Deliberate differences

- A compressed tag set that expands to more than 65,536 tags is an error
  (`TagError::TooMany`); packaging builds them all.
- Machine version numbers above glibc/musl 9.999, macOS/iOS 99.99, Android
  API 999 and Python minor versions above 99 are not expanded (packaging
  would build one entry per older version and never finish). A version
  number with more than 4,300 digits is accepted; CPython's `int()` raises
  `ValueError` and pip crashes.
- The machine model assumes the interpreter is what it says: an armhf
  build for `armv7l`/`armv8l` and an i386 build for `i686` (packaging reads the
  interpreter's ELF header), and no `_manylinux` module overriding manylinux
  compatibility (a distribution can ship one).
- `select` covers what the tags decide: no version specifiers, hashes, yanked
  files or sdists. CPython before 3.3 defaults to a UCS-4 build on Linux and
  UCS-2 elsewhere; use `--abi cp27m`/`cp27mu` to say otherwise.
- uv and other installers have their own tag logic (uv widens
  `--python-platform`); this crate is pip's.
