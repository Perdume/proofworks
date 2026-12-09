# pathguard research: oracle probes and replay programs

Everything here regenerates files that `crates/pathguard/tests/` compares
against. `make oracle-drift.pathguard` runs all of it in a scratch copy with
the pinned runtimes (CPython 3.13, Node 22, Go 1.24, JDK 21, plus rustc) and
requires the output to be byte-identical to what is committed.

## API oracle (`tests/oracle.rs`)

| step | writes |
|---|---|
| `python3 -I cases.py` | `cases.txt` (5,931 inputs, deterministic) |
| `python3 -I py_probe.py` | `tests/data/py.tsv`: `posixpath`, `ntpath`, `PurePosixPath`, `PureWindowsPath`, `unquote` (16 columns) |
| `node node_probe.js` | `tests/data/node.tsv`: `path.posix`, `path.win32`, `decodeURIComponent` (11) |
| `cd go && go run ./extract && go run .` | `go/winpath/winpath.go`, then `tests/data/go.tsv`: `filepath` for linux and windows, `path.Clean`, `PathUnescape` (14) |
| `LC_ALL=C.UTF-8 java Probe.java` | `tests/data/java.tsv`: `Path.resolve`, `normalize`, `startsWith`, `URLDecoder` (5) |
| `rustc -O -o rust_probe rust_probe.rs && ./rust_probe` | `tests/data/rust.tsv`: `Path::join`, `starts_with`, `components` (4) |

Bases are `/srv/app` and `C:\srv\app`; the Node probe fixes
`process.cwd()` at `/cwd` and `C:\cwd` so `resolve` is host-independent.

Go's Windows `path/filepath` cannot be called on Linux, so `go/extract`
copies it out of the running toolchain's `GOROOT` (`internal/filepathlite`
and `path/filepath`, `*_windows.go` variants) with `go/ast`, renames the
internal helpers, and writes a host-independent package `go/winpath`. The
one Win32 call (`syscall.FullPath`, reached by `IsLocal` for names such as
`NUL.txt`, whose answer depends on the Windows version) is a stub; the
probe records `?` whenever it was called. The model answers `?` where the
result depends on that call and `false` where an earlier element already
decides it, and the test accepts exactly those two.

Java needs a UTF-8 locale: under `LANG=C` `sun.jnu.encoding` is ASCII and
non-ASCII path strings come back as `?`.

## Replay oracle for the checks (`tests/idioms.rs`)

`idiom_cases.tsv` is the input: every string of up to 3 tokens over the
search alphabet of each OS, every witness `pathguard find` reports, and a
few hand-picked payloads (1,860 rows). It is generated from the binary, so
it is committed rather than re-derived:

```
cargo build --release -p pathguard
python3 -I idiom_cases.py ../../target/release/pathguard
```

Each language then runs its checks, written as an application would write
them, on those inputs and records `blocked`, `error:<Name>` or
`opens:<path>`:

| program | checks | writes |
|---|---|---|
| `python3 -I idioms.py` | `py.*`, `py.win.*` | `tests/data/idioms-py.tsv` |
| `node idioms.js` | `node.*`, `node.win32.*` | `tests/data/idioms-node.tsv` |
| `cd go && go run ./idioms` | `go.*`, `go.win.*` (via `winpath`) | `tests/data/idioms-go.tsv` |
| `LC_ALL=C.UTF-8 java Idioms.java` | `java.*` | `tests/data/idioms-java.tsv` |
| `rustc -O -o idioms_rs idioms.rs && ./idioms_rs` | `rust.*` | `tests/data/idioms-rust.tsv` |

`idioms.py` calls `Path.resolve()`, which touches the file system: it
refuses to run if `/srv/app` exists or `/srv` is a symlink, so the result
stays lexical.
