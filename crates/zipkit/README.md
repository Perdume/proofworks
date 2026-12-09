# zipkit

A ZIP toolkit with zero dependencies: reader, **name-only rewriter**, writer,
DEFLATE encoder and decoder, CRC-32. `no_std` + `alloc`,
`#![forbid(unsafe_code)]`, builds for `wasm32-unknown-unknown`, so the same
code runs in a CLI and in a single offline HTML page.

It is the engine of three Anollim tools: `zipfix` (Korean names in archives
moving between macOS and Windows), `csvfix` (writes `.xlsx` packages) and
`sendcheck` (reads `.xlsx` packages).

| module | what |
|---|---|
| `read` | end record with comment (last signature wins, as Info-ZIP and Python), ZIP64 locator/record, central directory, local headers, data descriptors with or without signature, ZIP64 extra `0x0001`, Info-ZIP Unicode Path `0x7075` (used only when its CRC matches the header name), extended timestamp `0x5455`, self-extractor prefixes. Refuses overlapping entries (zip-bomb shape) and caps entries and directory size. |
| `rewrite` | new local headers and central directory around the **original data bytes**, copied untouched: CRC-32s stay valid and encrypted entries keep working. Rename (bit 11 set or cleared, stale `0x7075` removed), drop or keep each entry; offsets recomputed; ZIP64 fields and end records when needed; data descriptors regenerated from the central directory. Output is a plan of new bytes and source ranges, so a 4 GiB archive is rewritten by streaming. |
| `write` | in-memory writer, stored / deflate / auto (already-compressed extensions and incompressible data stay stored), ZIP64 when needed, deterministic output. |
| `deflate` | raw DEFLATE, levels 0–9: hash chains, lazy matching, per block the smallest of stored, fixed and dynamic Huffman. |
| `inflate` | raw DEFLATE decoder with an output cap; accepts exactly the streams zlib accepts. |
| `crc32` | CRC-32 (IEEE), slicing-by-8. |
| `cp437` | the ZIP default name encoding. |

Name bytes are not interpreted beyond the flags. Deciding whether a name
without bit 11 is UTF-8, CP949 or CP437 is the caller's job (`zipfix`).

## Use

```rust
use zipkit::read::Archive;
use zipkit::rewrite::{rewrite, Edit, Host, RewriteOptions};

let a = Archive::open(&bytes[..])?;
let edits: Vec<Edit> = a.entries.iter().map(|e| {
    if e.name.starts_with(b"__MACOSX/") { Edit::Drop }
    else { Edit::Rename { name: fixed_name(&e.name), utf8: true } }
}).collect();
let opt = RewriteOptions { host: Host::Unix, ..Default::default() };
let out = rewrite(&a, &edits, &opt)?.assemble(&bytes[..])?;
```

```rust
use zipkit::write::{Writer, FileOptions};
let mut w = Writer::new();
w.add_file(b"[Content_Types].xml", xml, &FileOptions::default())?;
let zip: Vec<u8> = w.finish(b"");
```

`Archive::extract(src, entry, max_out)` inflates one entry and checks its size
and CRC-32; `max_out` caps the output whatever the header claims.

CLI (`cargo run -p zipkit --release -- ...`):

```
zipkit list <zip>                  index, flags, method, sizes, CRC, name (hex and lossy)
zipkit test <zip>                  decompress every entry, check CRC-32
zipkit cat <zip> <index>           one entry's data to stdout
zipkit deflate [level] < in > out  raw DEFLATE
zipkit inflate < in > out          raw DEFLATE decode
zipkit zip <out.zip> <file>...     new archive, UTF-8 names
zipkit rewrite <in> <out> <plan>   plan lines: <index>\t keep | drop | utf8:<hex name> | raw:<hex name>
```

## A reader finding: `Host::Unix`

Info-ZIP UnZip 6.0 as shipped by Debian translates names of entries made on a
FAT host (version-made-by host 0: Java, 7-Zip, Windows Explorer) from an OEM
code page **even when bit 11 says UTF-8**. A Java-written `보고서/` lists and
extracts as `ы│┤ъ│аьДЬ/`. Entries made on Unix are left alone, so
`RewriteOptions { host: Host::Unix, .. }` re-labels FAT/HPFS/NTFS/VFAT entries
as Unix-made and fills in the equivalent mode (`0644`/`0755`, read-only bit
kept; without a mode UnZip would create files with permissions `000`). The
writer always marks entries as Unix-made for the same reason. For names in a
DOS code page (CP949 without the flag), `Host::Dos` does the opposite, so that
`unzip -O cp949` applies.

## Gate

`make verify.zipkit` (about 25 s on 4 vCPU):

- inflate agrees with zlib on every stream of a 600-stream corpus (zlib's
  verdict and, when it accepts, identical output; a third of the streams are
  mutated), and on a fresh 10,000-stream corpus from the live zlib with a
  random seed;
- 10,000 deflate outputs (levels 0–9, inputs up to 300 KB of several shapes)
  round-trip through zipkit's inflate and decode to the original with zlib;
- 12 fixtures from Python `zipfile` (plain, forced ZIP64, streamed with data
  descriptors), Info-ZIP `zip`, Java `ZipOutputStream` (UTF-8 and MS949),
  Go `archive/zip`, and hand-built macOS Finder / Korean Windows / Unicode
  Path / self-extractor / signature-less descriptor shapes: names, flags,
  CRCs and sizes as Python's `zipfile` records them, every entry extracts, a
  rename-everything rewrite keeps every data byte;
- every archive the writer and rewriter produced is read by Python `zipfile`
  (names, `testzip`, contents) and by Info-ZIP `unzip -t` / `unzip -Z1`;
- 110,000 mutated deflate streams and 200,000 mutated archives through
  open, extract and rewrite without a panic.

`make verify-full` adds a sparse 4.1 GiB archive (ZIP64 sizes, an entry past
the 4 GiB mark) renamed by the streaming CLI and read back with CRC by Python
and `unzip -t`, and regenerates the fixtures from the live writers.

Measured on this repository's CI-sized machine: inflate 290–355 MB/s, deflate
level 6 22–28 MB/s (sizes within 0.1% of zlib's at the same level), a
name-only rewrite of a 200 MB, 1,000-entry archive in 73 ms.
