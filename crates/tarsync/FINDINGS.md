# Reader differentials found by tarsync

These are cases where widely used tar readers disagree about what an archive
contains. They were found by the differential run behind tarsync's soundness
gate (`research/tarsync/record.py`) and by the real-archive corpus, then
reduced by hand to the minimal reproducers in `corpus/findings/`.

**Disclosure status: none of these has been reported upstream.** This
repository is private; whether and how to report them (privately, to the
tar-rs and node-tar maintainers first) is the repository owner's decision.

## How to check

```sh
make -C crates/tarsync verify        # tarsync gives each reproducer its recorded verdict
make -C crates/tarsync oracles       # build the pinned readers (go, node, cargo, network once)
make -C crates/tarsync findings      # every reproducer still splits the readers exactly as below
```

`research/tarsync/findings/make_repros.py` builds every reproducer byte for
byte, so each one can be read as code. `findings.py` checks the committed
files against it, runs the six readers, and compares their output with
`corpus/findings/expected.txt`, which is quoted below.

Readers, pinned (the latest releases on 2026-12-08 unless noted):

| letter | reader | version |
|---|---|---|
| g | GNU tar, extract semantics (`tar -xvvO`) | 1.35 |
| p | CPython `tarfile` | 3.13 |
| o | Go `archive/tar` | 1.24.7 |
| r | tar-rs (`tar` crate) | 0.4.46, latest on crates.io |
| 7 | node-tar, default (non-strict) mode | 7.5.24, latest 7.x; npm 12.2.3 depends on `tar ^7.5.22` |
| 8 | node-tar, default (non-strict) mode | 8.1.5, latest |

Each reader's output is its member list: kind, name, size of the data it
delivers, mtime and device numbers.

## Summary

| id | reader | what happens | effect | tarsync |
|---|---|---|---|---|
| F1 | tar-rs 0.4.46 | a newline inside a pax value makes it ignore the `size` record that follows | member smuggling: tar-rs lists a file no other reader lists | rejects, X14 |
| F2 | tar-rs 0.4.46 | a pax `x` (or GNU `L`/`K`) header with v7 or old-ustar magic is returned as an entry and not applied | member smuggling, as F1 | rejects, H10 |
| F3 | tar-rs 0.4.46 | pax `mtime` is not applied (pax `size`, `uid`, `gid` are) | wrong mtimes on extraction | accepts: mtime is outside tarsync's guarantee |
| F4 | node-tar 7.5.24 | after dropping a regular file that carries a linkname, the pending GNU long name is applied to the next member | content substitution: one file's data lands under another file's name, two files vanish | rejects, M05 |
| F5 | node-tar 7.5.24 and 8.1.5 | a header with a bad checksum is skipped and the next block, which is member data, is parsed as a header | member smuggling: CPython stops quietly, node-tar lists files from inside another file's data | rejects, H01 |
| F6 | node-tar 7.5.24 and 8.1.5 | device numbers in GNU-format headers are ignored (read as 0,0) | wrong device nodes | rejects, H09 |
| F7 | GNU tar 1.35 | the star layout of the POSIX prefix field is parsed for atime/ctime; a non-octal digit there is a fatal error | GNU tar refuses an archive every other reader extracts | rejects, H04 |
| F8 | tar-rs 0.4.46 and node-tar 7.5.24 | a symlink header with a non-zero size has that many bytes skipped as data; GNU tar, CPython and Go read the next header there | member smuggling: tar-rs and node-tar 7 do not see a file the others extract | rejects, M04 |

### Relation to published advisories

The same class of bug, two readers splitting the member stream differently,
has had several advisories in 2025 and 2026. All of them are fixed in the
versions above, and none covers the mechanisms here:

- tar-rs: [RUSTSEC-2026-0068 / CVE-2026-33055](https://rustsec.org/advisories/RUSTSEC-2026-0068)
  (pax `size` ignored when the header size is non-zero, fixed in 0.4.45) and
  [GHSA-3pv8-6f4r-ffg2](https://osv.dev/vulnerability/GHSA-3pv8-6f4r-ffg2)
  (pax header applied to an intermediate `L` header, fixed in 0.4.46).
- tokio-tar and astral-tokio-tar: [CVE-2025-62518](https://advisories.gitlab.com/cargo/astral-tokio-tar/CVE-2025-62518/)
  (pax `size` ignored when the header size is 0) and
  [CVE-2026-32766](https://osv.dev/vulnerability/CVE-2026-32766) (invalid pax
  extensions silently skipped, fixed in astral-tokio-tar 0.6.0).
- node-tar: [GHSA-vmf3-w455-68vh / CVE-2026-53655](https://osv.dev/GHSA-vmf3-w455-68vh)
  (pax `size` applied to an intermediate `L`/`K` header, fixed in 7.5.16) and
  [GHSA-gvwx-54wh-qm9j](https://osv.dev/GHSA-gvwx-54wh-qm9j) (NUL in a pax
  path, fixed in 7.5.17).

This search covered OSV, RustSec and the GitHub advisory database for these
two packages on 2026-12-08. It is not proof that nobody has reported these
mechanisms privately.

## F1. tar-rs: a newline in a pax value hides the records after it

Reproducer: `corpus/findings/F1-tarrs-pax-newline.tar`

A pax `x` header carries `15 comment=x\ny\n` followed by `13 size=1024\n`.
Pax records are length-delimited, so the newline is part of the comment
value. The next header, `readme.txt`, has size 0 in its ustar field; the pax
record makes it 1024, covering a complete planted header for `smuggled.sh`
and its data block.

```
F1-tarrs-pax-newline.tar
  g+p+o+7+8    F 'readme.txt' size=1024 mtime=1700000000 ; F 'post.txt' size=5 mtime=1700000000
  r            F 'readme.txt' size=0 mtime=1700000000 ; F 'smuggled.sh' size=5 mtime=1700000000 ; F 'post.txt' size=5 mtime=1700000000
```

tar-rs splits the pax data at newlines, so after the comment it no longer
sees `size=1024`, and it extracts `smuggled.sh`. Every other reader treats it
as the content of `readme.txt`. A scanner built on any of the other five
readers never sees `smuggled.sh`; `cargo` or any tool built on tar-rs writes
it to disk. The 2026 fixes for pax `size` (RUSTSEC-2026-0068,
GHSA-3pv8-6f4r-ffg2) do not cover this path.

tarsync rule: X14 pax-newline.

## F2. tar-rs: extension headers under v7 or old-ustar magic are not applied

Reproducer: `corpus/findings/F2-tarrs-v7-pax.tar`

The same layout as F1, but the pax header is well-formed and its magic field
is all zero (v7). Under v7 or old-GNU-ustar (`ustar\0\0\0`) magic, tar-rs
does not recognize `x`, `L` or `K` as extension headers: it returns the pax
header as an ordinary entry of unknown type and ignores its records.

```
F2-tarrs-v7-pax.tar
  g+p+o+7+8    F 'readme.txt' size=1024 mtime=1700000000 ; F 'post.txt' size=5 mtime=1700000000
  r            ?x 'PaxHeaders/x' size=0 mtime=1700000000 ; F 'readme.txt' size=0 mtime=1700000000 ; F 'smuggled.sh' size=5 mtime=1700000000 ; F 'post.txt' size=5 mtime=1700000000
```

The same split appears with a GNU `L` header under old-ustar magic
(`corpus/ambiguous/H10-L-old.tar`): tar-rs keeps the short name, the others
use the long one.

tarsync rule: H10 extension-magic.

## F3. tar-rs: pax mtime is not applied

Reproducer: `corpus/findings/F3-tarrs-pax-mtime.tar`

```
F3-tarrs-pax-mtime.tar
  g+p+o+7+8    F 'readme.txt' size=6 mtime=1234567890
  r            F 'readme.txt' size=6 mtime=1700000000
```

tar-rs 0.4.46 copies pax `size`, `uid` and `gid` into the entry header
(`archive.rs`, around line 335) but not `mtime`, and `unpack` sets file times
from the header field (`entry.rs`, `get_mtime`). In the real corpus, 115 of
the 300 PyPI sdists carry pax `mtime` records, and in 33 of them at least one
member's pax mtime is more than a second away from its header field, so
tar-rs gives those files a visibly different time. The effect is wrong
timestamps, not different files, so tarsync leaves mtime out of its
guarantee instead of rejecting these archives.

## F4. node-tar 7: a dropped entry passes its long name to the next member

Reproducer: `corpus/findings/F4-node7-longname-carryover.tar`

Members: `pre.txt`; a GNU `L` header with `long-name-for-the-first-file`;
`first` (a regular file that also carries a linkname, `x`); `second`.

```
F4-node7-longname-carryover.tar
  g+p+o+r+8    F 'pre.txt' size=4 mtime=1700000000 ; F 'long-name-for-the-first-file' size=6 mtime=1700000000 ; F 'second' size=7 mtime=1700000000
  7            F 'pre.txt' size=4 mtime=1700000000 ; F 'long-name-for-the-first-file' size=7 mtime=1700000000
```

node-tar 7.5.24 drops `first` (a linkname is not allowed on a regular file)
but keeps the pending long name, then applies it to `second`. The result is
that the content of `second` is written under the long name, and neither
`first` nor `second` is extracted. node-tar 8.1.5 behaves like the other
readers. 7.x is still what npm 12 depends on (`tar ^7.5.22`).

tarsync rule: M05 link-on-non-link.

## F5. node-tar: resynchronizing after a bad checksum reads member data as headers

Reproducer: `corpus/findings/F5-node-badsum-resync.tar`

Members: `hello.txt`; `readme.txt` with a checksum off by one, size 512,
whose data is a complete header for `smuggled.sh`; then `smuggled.sh`'s data
and `post.txt`.

```
F5-node-badsum-resync.tar
  7+8          F 'hello.txt' size=6 mtime=1700000000 ; F 'smuggled.sh' size=5 mtime=1700000000 ; F 'post.txt' size=5 mtime=1700000000
  p            F 'hello.txt' size=6 mtime=1700000000
  r            error: archive header checksum mismatch
  o            error: archive/tar: invalid tar header
  g            error: tar: Skipping to next header
```

In its default (non-strict) mode, node-tar warns about the bad header, skips
one block and parses the next block, which is member data, as a header. GNU
tar, Go and tar-rs stop with an error. CPython stops quietly and reports only
`hello.txt` without an error, so a Python-based scanner and a node-based
installer such as npm (which uses node-tar) see different files with no
error on either side. With `strict: true`, node-tar 8 stops at the bad
header; node-tar 7 reports the error but still emits the members after it.

tarsync rule: H01 checksum-mismatch.

## F6. node-tar: device numbers in GNU headers are ignored

Reproducer: `corpus/findings/F6-node-gnu-devnums.tar`

```
F6-node-gnu-devnums.tar
  g+p+o+r      C 'null' size=0 mtime=1700000000 dev=1,3
  7+8          C 'null' size=0 mtime=1700000000 dev=0,0
```

node-tar reads `devmajor`/`devminor` only when the magic is POSIX `ustar\0`.
GNU-format archives (GNU tar's default) store them in the same place.

tarsync rule: H09 device-numbers.

## F7. GNU tar: star times in the prefix field make extraction fail

Reproducer: `corpus/findings/F7-gnu-star-times.tar`

The POSIX prefix field holds 131 zero bytes and then `1x345670123 ` and
`15536600000 ` at offsets 476 and 488, the place where star and node-tar
store atime and ctime.

```
F7-gnu-star-times.tar
  p+o+r+7+8    F 'readme.txt' size=6 mtime=1700000000
  g            error: tar: Archive contains '1x345670123 ' where numeric time_t value expected
```

GNU tar recognizes the star layout from the shape of these fields (the
prefix ends with a NUL at byte 130, and each time starts with an octal digit
and ends with a space) and then parses the times strictly, so one bad digit
stops extraction. The other readers
ignore those bytes. Real node-tar archives use this layout with valid octal,
which tarsync accepts.

tarsync rule: H04 string-field.

## F8. tar-rs and node-tar 7: data after a symlink header with a non-zero size

Reproducer: `corpus/findings/F8-tarrs-symlink-size.tar`

A symlink `link` with size 1024 in its header, followed by a complete planted
header and data block for `smuggled.sh`, then `post.txt`.

```
F8-tarrs-symlink-size.tar
  g+p+o        S 'link' size=0 mtime=1700000000 ; F 'smuggled.sh' size=5 mtime=1700000000 ; F 'post.txt' size=5 mtime=1700000000
  r+7          S 'link' size=0 mtime=1700000000 ; F 'post.txt' size=5 mtime=1700000000
  8            error: TAR_BAD_ARCHIVE: SymbolicLink entry with a body
```

POSIX says the size of links and symlinks shall be zero and that no data
records follow them. GNU tar, CPython and Go therefore read the next block
as a header and extract `smuggled.sh`. tar-rs and node-tar 7 skip the
declared size as data and never see it. node-tar 8 refuses the archive. For
a directory with a non-zero size, tar-rs is alone on its side: every other
reader, node-tar 7 included, extracts the planted member
(`corpus/ambiguous/M04-x7377.tar`).

tarsync rule: M04 size-on-non-file.

## Not a reader bug: stale data after the end marker

`jlha-utils_0.1.6.orig.tar.gz` from Debian holds two checksum-valid headers
after its end-of-archive marker, left over from an earlier, longer archive
written into the same file. The six readers stop at the marker;
`tar --ignore-zeros`, which is how concatenated archives are read, extracts
two more Java files. tarsync rejects it with S05 (see
`corpus/real/REJECTED.md`).
