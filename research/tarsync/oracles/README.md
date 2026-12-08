# tarsync differential oracles

Each oracle reads archive paths on stdin (one per line) and prints one JSON
line per archive:

    {"m": [[kind, name, link, size, mode, sha, uid, gid, mtime, dev], ...]}  # parsed fine
    {"m": [...members read before the error...], "err": "msg"}   # error

Normalized member record (same in every oracle):

| field | meaning |
|---|---|
| kind | `F` regular, `D` dir, `S` symlink, `H` hardlink, `C` char dev, `B` block dev, `P` fifo, `?x` anything else (x = raw typeflag) |
| name | path bytes, trailing `/` stripped, latin-1 mapped (one char per byte) |
| link | link target bytes, latin-1 mapped (`""` if none) |
| size | bytes of content actually delivered for `F`, else 0 |
| mode | permission bits `& 0o7777` |
| sha | first 16 hex of sha256(content) for `F`, else `""` |
| uid, gid | numeric owner after pax overrides, as the reader applies them |
| mtime | whole seconds (floor) after pax overrides, as the reader applies them |
| dev | `"major,minor"` for `C` and `B`, else `""` |

pax global headers (`g`) are metadata, not members: Go and tar-rs return
them as entries, so those two oracles drop them; the others never list them.

| oracle | version (pinned) | build |
|---|---|---|
| `gnu` | GNU tar 1.35 (`tar -xvvO`, extract semantics, listing on stderr) | system |
| `python` | CPython 3.13 `tarfile` | system |
| `go` | Go 1.24.7 `archive/tar` | `go build` |
| `rust` | tar-rs 0.4.46 (`tar` crate) | `cargo build --release` |
| `node7` | node-tar 7.5.24 (npm 10/11 bundle line), lenient mode as npm uses it | `npm ci` |
| `node8` | node-tar 8.1.5 (latest), lenient mode | `npm ci` |

`build.sh` builds everything into `research/tarsync/oracles/bin/`.
`run.py` runs all of them over a directory of archives in parallel.
