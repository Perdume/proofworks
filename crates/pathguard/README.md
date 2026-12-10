# pathguard

Which "is this path inside the base directory?" checks a user-supplied path
gets past, in Python, Node.js, Go, Java and Rust, and where the operating
system (POSIX or Windows) actually opens the result.

Path traversal keeps coming back because each language's `join`,
`normalize` and `resolve` treat `..`, absolute inputs, drive letters, UNC
names and `\` differently, and the check in front of them is written
against what the author expects rather than what the call returns. The
usual ways out are a string prefix test without a separator (`/srv/app2`
starts with `/srv/app`), checking before normalizing or before
percent-decoding, an absolute input that makes `join` discard the base, and
on Windows a drive, a UNC path or `\` that a POSIX-style check never looks
at. pathguard runs a catalog of 34 such checks, each a few lines of real
code in its own language, on exact models of those path APIs, and searches
for the shortest inputs that get out.

- `no_std` + `alloc`, zero dependencies, `#![forbid(unsafe_code)]`, builds
  for `wasm32-unknown-unknown`.
- Models, each held to the real runtime on 5,931 recorded inputs:
  CPython 3.13 `posixpath`, `ntpath` and `pathlib` pure paths, Node 22
  `path.posix` and `path.win32`, Go 1.24 `path/filepath` for `GOOS=linux`
  and `GOOS=windows` (including `IsLocal`, `Rel` and `Clean`), Java 21
  `java.nio.file.Path` on Unix, Rust `std::path` on Unix, and the four
  percent-decoders checks get wrong (`urllib.parse.unquote`,
  `decodeURIComponent`, `url.PathUnescape`, `URLDecoder.decode`).

## Use

```
pathguard check [--os posix|windows] [--base DIR] [--win-base DIR] [--json] INPUT...
pathguard api   [--os ...] INPUT...      # what each language's join / normalize / resolve returns
pathguard find  [--depth N] [CHECK...]   # shortest inputs that get past each check
pathguard list  [--json]                 # the checks and the code each one models
```

An `INPUT` of `-` reads one input per line from standard input. Exit status
0 means nothing escaped, 1 that an input escaped a check (`check`, `find`),
2 a usage or I/O error. `--json` prints one object per input (or per check
for `find`) in the workspace's common shape ([CLI.md](../../CLI.md)): `input`,
`ok`, one finding per escape (`pathguard/<kind>`), then the details. `list
--json` prints the catalog.

```console
$ pathguard check --os posix '../app2/x'
input '../app2/x'
  ESCAPES  py.abspath-startswith                opens /srv/app2/x  [sibling-prefix]
  blocked  py.abspath-startswith-sep
  ...
  ESCAPES  java.resolve-startswith              opens /srv/app/../app2/x  (lands /srv/app2/x)  [sibling-prefix]
  blocked  java.resolve-normalize-startswith
  ESCAPES  java.string-startswith               opens /srv/app2/x  [sibling-prefix]
  ESCAPES  rust.join-starts-with                opens /srv/app/../app2/x  (lands /srv/app2/x)  [sibling-prefix]
  blocked  rust.components-normal
  8 of 23 checks let it out

$ pathguard find py.win.posix-style-check node.decode-after-check
FAILS  py.win.posix-style-check
       '\'            opens C:\  [absolute-input]
       'D:'           opens D:  (lands D:\)  [other-drive]
       '..\'          opens C:\srv\app\..\  (lands C:\srv)  [dot-dot]
       '..\app2'      opens C:\srv\app\..\app2  (lands C:\srv\app2)  [sibling-prefix]
       '\\x\x'        opens \\x\x  [unc]
       '\\.\x'        opens \\.\x  [device-namespace]
FAILS  node.decode-after-check
       '.%2e'         opens /srv  [dot-dot]
       '.%2e/app2'    opens /srv/app2  [sibling-prefix]
```

`opens` is the string the program passes to `open`; `lands` is where the OS
resolves it when that differs. Statuses: `escapes` (accepted, outside the
base), `inside`, `device` (accepted, opens a DOS device such as `NUL`),
`unopenable` (Windows would refuse the name), `blocked`, `error` (the code
raised before opening anything). Each escape is classified as
`sibling-prefix`, `absolute-input`, `other-drive`, `unc`, `device-namespace`
or `dot-dot`.

As a library:

```rust
use pathguard::idiom::{self, Status};
use pathguard::land::Os;
use pathguard::search;

let check = idiom::find("go.join-hasprefix").unwrap();
let ctx = idiom::default_ctx(Os::Posix); // base /srv/app
assert_eq!(check.verdict(ctx, "../app2/x").status, Status::Escapes);

let report = search::search(check, ctx, &search::alphabet(Os::Posix, ctx.base), 4);
assert_eq!(report.witnesses[0].input, "../app2");
```

`pathguard::{python, node, golang, java, rust_std, decode}` expose the
language models directly (`python::ntpath::normpath`,
`node::win32::resolve`, `golang::clean(Goos::Windows, ..)`, ...);
`pathguard::land` is the OS model and `pathguard::api` the per-language
table behind `pathguard api`.

## The catalog

`pathguard list` prints each check with its code. 23 run on POSIX, 11 on
Windows. On the lexical model, 16 fail and 18 hold:

| fails | holds |
|---|---|
| `os.path.abspath(join(base, p)).startswith(base)` | ... `.startswith(base + os.sep)`, `os.path.commonpath` |
| `PurePath(base) / p` then `is_relative_to(base)` | `(Path(base) / p).resolve().is_relative_to(base)` |
| `'..' in p.split('/')`, one-pass `p.replace('../', '')` | |
| any check that runs before `unquote` / `decodeURIComponent` | |
| `path.join` / `path.resolve` then `startsWith(base)` | `path.resolve` then `startsWith(base + sep)`, `path.relative` |
| `filepath.Join` then `strings.HasPrefix(full, base)` | ... `HasPrefix(full, base + sep)`, `filepath.IsLocal`, `filepath.Rel` |
| `base.resolve(p).startsWith(base)` (Java, not normalized) | `base.resolve(p).normalize().startsWith(base)` |
| `base.resolve(p).normalize().toString().startsWith(base.toString())` | |
| `base.join(p).starts_with(base)` (Rust, not normalized) | every component of `p` is `Component::Normal` |
| Windows: POSIX-style check in front of `ntpath.join` | Windows: `normpath` + separator, `path.win32` resolve / relative |
| Windows: `PureWindowsPath.is_relative_to`, decode after check | Windows: `filepath.IsLocal`, `filepath.Rel`, `Join` + separator |
| Windows: `filepath.Join(base, path.Clean("/" + p))` | `filepath.Join(base, path.Clean("/" + p))` on POSIX |

The last line is a real difference between the operating systems: on POSIX,
`path.Clean("/" + p)` pins every `..` at the root (this is how
`net/http.Dir` confines requests), so the check holds; on Windows
`path.Clean` does not know `\`, so `..\` reaches `filepath.Join` intact and
`Join` folds it against the base.

## What is checked

`make verify` (about 25 s):

- **oracle**: 50 API columns from the models equal the recorded outputs of
  CPython 3.13, Node 22, Go 1.24, Java 21 and rustc on all 5,931 inputs of
  `research/pathguard/cases.txt`: every string of up to 3 tokens over 16
  path tokens, every 4-token string over the core 5, 1,000 seeded random
  strings, and hand-picked Windows, UNC, device, percent-encoded and
  non-ASCII inputs. 0 mismatches.
- **replay**: each of the 34 checks, written in its own language
  (`research/pathguard/idioms.*`), runs on 1,860 inputs (every string of up
  to 3 search tokens and every witness `find` reports); its outcomes
  (blocked, error name, or the opened path) equal the model's on all 25,320.
- **search**: the 16 checks catalogued as failing have an escaping input,
  and the 18 catalogued as holding have none among all inputs of up to 6
  tokens on POSIX and 5 on Windows (4.46M runs).
- **land**, **robustness** (40,000 random base/input pairs through every
  model, no panic), **cli**, and the doctest.

`make verify-full` adds a search one token deeper (37.5M runs, about 45 s)
and `make oracle-drift.pathguard`, which re-runs all five runtimes in a
scratch directory (Go's Windows `filepath` is re-extracted from the
toolchain's own source) and requires the 12 recorded files to come out
byte-identical.

## Limits

- **Lexical only.** Neither model follows symbolic links, junctions, bind
  mounts or hard links. A check that holds here can still be escaped
  through a link inside the base; only `resolve()` / `realpath` /
  `EvalSymlinks` after the check, or opening with `O_NOFOLLOW` /
  `openat2(RESOLVE_BENEATH)`, closes that.
- **"Holds" means within the search bound**, over the token alphabet in
  `src/search.rs`. It is not a proof for all strings.
- **The Windows OS model is Microsoft's documentation**, not a run on
  Windows: the current directory is `C:\cwd` and other drives' current
  directories are their roots, trailing periods and spaces are trimmed as
  documented, and legacy device names (`NUL`, `com1.txt`) open the device
  as on Windows 10 and earlier. The Windows
  *language* models are oracle-checked (CPython `ntpath` and
  `PureWindowsPath`, Node `path.win32`, Go `filepath` built for Windows),
  but CPython on Windows uses a C `normpath` and Win32 calls for
  `abspath`, so Python checks that call `abspath` are modelled on POSIX
  only.
- **Java and Rust are modelled on Unix only.**
- Inputs are UTF-8 strings. Invalid UTF-8 from `PathUnescape` is shown as
  `~hex:`; Python `unquote` and Java `URLDecoder` replacement characters
  follow each runtime's rule.

## Research

`research/pathguard/` holds the probes and the replay programs; see its
README for how the corpora are generated.
