# tarsync

A tar verifier that accepts an archive only when GNU tar, CPython `tarfile`,
Go `archive/tar`, tar-rs and node-tar (7 and 8) all read it as the same list
of members, and otherwise names the rule that makes it ambiguous.

Tar readers disagree on the corners of the format, and every disagreement is
a way to show a scanner one set of files and extract another. That class of
bug has produced a steady run of advisories (CVE-2025-62518,
CVE-2026-32766, CVE-2026-33055, CVE-2026-53655), and the readers above still
split on the reproducers in [FINDINGS.md](FINDINGS.md). Put tarsync in
front of whatever extracts or scans uploads, and both sides see the same
files.

- `no_std` + `alloc`, zero dependencies, `#![forbid(unsafe_code)]`, builds
  for `wasm32-unknown-unknown`.
- One pass, linear time, at most 64 KiB of metadata buffered per member.
- Built-in strict gzip decoder (single member, CRC and length checked).

## Use

```rust
let canon = tarsync::verify(&bytes)?;        // strict policy
for m in &canon.members {
    println!("{} {} {}", m.kind.letter(), m.path, m.size);
    let data: &[u8] = canon.data(&bytes, m);
}
```

`verify_with(&bytes, Policy::AMBIGUITY_ONLY)` applies only the ambiguity
rules. `Reader` (feature `std`, on by default) applies the same rules over
any `io::Read`, member by member. A problem later in the stream is found only
when the reader gets there, so act on the members only after `next_member`
returned `Ok(None)`, or stage the extraction and commit it then.

CLI:

```
tarsync verify [--policy strict|ambiguity] [--json] [--quiet] FILE...   # .tar or .tar.gz
tarsync list FILE
tarsync explain [RULE]
```

Exit status 0 means accepted, 1 rejected, 2 a usage or I/O error.

## What is guaranteed

If tarsync accepts an archive, each of the six reader builds lists exactly
the members tarsync lists, without an error, with the same kind, path, link
target, size, permission bits, content, uid, gid and device numbers. mtime is
not part of the guarantee: tar-rs ignores pax `mtime` (FINDINGS.md F3), and
CPython rounds the header field.

How far that is checked:

- **Bounded model check, exhaustive over a finite space B** (`tests/bounded.rs`,
  part of `make verify`, about 2 s). `tests/models/` holds an executable model
  of each reader, transcribed from its source: GNU tar 1.35 (the Ubuntu 24.04
  build, `1.35+dfsg-3ubuntu0.4`), CPython 3.13 `tarfile`, Go 1.24.7
  `archive/tar`, tar-rs 0.4.46, node-tar 7.5.24 and 8.1.5. B holds 183,014
  archives, the union of 22 full products (`tests/common/bounded.rs`):
  every typeflag byte under 8 magics; 21 encodings of 16 boundary values in
  each numeric field; 96 checksum forms; names, link targets and prefixes;
  40 pax keys x 32 values on every member type; every pair of 12 pax keys
  x 8 values; 32 pax record syntaxes; every chain of up to three extension
  headers over 13 header kinds, and of exactly four over five; 32 changes to an extension header's own fields; device
  numbers, modes against typeflags, two related members, long names and
  ustar prefix splits at their exact lengths, 32 unusual names, extension
  data around block boundaries, extension and member headers under
  different magics, link targets from the header field, pax `linkpath`
  and `K`; end-of-archive layouts; record padding. For
  every one of the 42,517 archives of B that tarsync accepts, all six models list exactly
  tarsync's members.
- **The models are held to the real readers.** They reproduce all 185,610
  recorded verdicts of the six real readers on the 30,935-archive soundness
  record (`tests/models_fidelity.rs`, in `make verify`), and `make
  verify-full` runs the six real readers over all 42,517 accepted archives
  of B and requires the same listing as tarsync and as each model
  (`research/tarsync/bounded.py`, 255,102 reader runs, 0 differences).
- **Random archives checked against the models.** The models run about
  45,000 archives a second, so the random generator behind the soundness
  record is also checked against them at a scale the real readers cannot
  reach: 30,000,000 archives on seeds never recorded (`make model-fresh
  MODEL_FRESH_N=30000000`), 12,452,639 accepted, 0 read differently. A
  100,000-seed slice runs in `make verify`.
- **Outside B** the claim rests on the differential runs below and on the
  rules being conservative where no split was found. It is a statement
  about these six pinned builds; another reader version can disagree where
  these do not.

The bounded and random model checks found accepted archives that the
readers read differently, in nine constructions the recorded random runs
had never produced: a uid or gid above 2^32-1, a base-256 value from 2^53,
a pax key that starts with a blank, a checksum of eight digits with no
terminator, a v7 first header that starts with a compression signature, a
global header with no member after it, an extension header with an empty
name (or an `L`/`K` header with a link name), which node-tar 7 drops along
with the path it carries, and a link whose header link field is empty while
a pax `linkpath` or `K` gives the target, which node-tar 7 drops while
handing its long name and target to the next member (one archive in the
first 10,000,000 random seeds), and a size field with a space after its
NUL terminator, which node-tar 8 rejects as an invalid size (one archive
in the next 20,000,000). S06, M09 and stricter H03, X01, X10, M01, M05 and
M06 close them. The eight-digit checksum also occurs in two real
Debian archives that node-tar lists as empty; tarsync accepted both before
and rejects them now ([corpus/real/REJECTED.md](corpus/real/REJECTED.md)).

tarsync also rejects 3,786 generated archives on which the six readers
agreed; those are the price of simple rules.

## Rules

`tarsync explain` prints each rule with the reader split behind it.

| code | name | | code | name |
|---|---|---|---|---|
| S01 | partial-block | | M01 | empty-name |
| S02 | truncated-data | | M02 | not-utf8 |
| S03 | missing-end-marker | | M03 | trailing-slash |
| S04 | lone-zero-block | | M04 | size-on-non-file |
| S05 | data-after-end | | M05 | link-on-non-link |
| S06 | compression-magic | | M06 | empty-link-target |
| H01 | checksum-mismatch | | M07 | absolute-path |
| H02 | checksum-signed | | M08 | parent-component |
| H03 | numeric-field | | M09 | owner-range |
| H04 | string-field | | X01 | pax-syntax |
| H05 | magic | | X02 | pax-duplicate-key |
| H06 | reserved-bytes | | X03 | pax-empty-value |
| H07 | unsupported-type | | X04 | pax-bad-value |
| H08 | mode-type-bits | | X05 | pax-unsupported-key |
| H09 | device-numbers | | X06 | pax-size-mismatch |
| H10 | extension-magic | | X07 | global-override |
| | | | X08 | meta-repeated |
| P01 | backslash (policy) | | X09 | meta-mixed |
| P02 | duplicate-path (policy) | | X10 | meta-dangling |
| P03 | hardlink-target (policy) | | X11 | meta-too-large |
| P04 | through-symlink (policy) | | X12 | longname-format |
| | | | X13 | global-inside-meta |
| | | | X14 | pax-newline |

S = stream structure, H = header fields, M = member semantics, X = pax and
GNU extensions, P = policy (only in `Policy::STRICT`, the default).
`corpus/ambiguous/INDEX.tsv` holds a minimized witness for every S, H, M and
X rule, with the reader split it produces. S03 (missing end marker) is
defensive: no reader split was found for it, but it is the only signal of
truncation at a member boundary.

## Results

| check | result |
|---|---|
| bounded model check: all 183,014 archives of B against the six reader models | 42,517 accepted, 0 read differently by any model |
| the same 42,517 accepted archives through the six real readers (`make verify-full`) | 0 read differently by any reader; every model matches its reader |
| random model check: 30,000,000 generated archives on new seeds against the six reader models | 12,452,639 accepted, 0 read differently by any model |
| model fidelity: the six models on the 30,935-archive soundness record | 185,610 of 185,610 recorded reader verdicts reproduced |
| soundness: generated archives (10,935 bounded-exhaustive + 20,000 random) run through all six readers | 8,717 accepted, 0 accepted archives read differently by any reader; all 18,432 reader splits rejected |
| soundness on seeds never recorded (`make fresh FRESH_N=100000 FRESH_SEED=2000000`) | 41,743 of 100,000 accepted, 0 read differently by any reader |
| real archives: crates.io 400, npm 400, PyPI 300, Debian 200, GNU 99, Docker Hub layers 60, local writers 9 | 1,462 of 1,468 accepted by the ambiguity rules; the 6 rejections are real reader splits ([corpus/real/REJECTED.md](corpus/real/REJECTED.md)) |
| strict policy on the same archives | 1,457 accepted; 5 more rejected for P02 (the same path stored twice) |
| mutated inputs (bit flips, truncation, block splices, zero blocks, re-checksummed header edits) | 1,000,000 inputs, no panic |
| time | linear: 4x the members takes 4-5x the time |
| reader bugs found | 8, in tar-rs 0.4.46, node-tar 7.5.24 and 8.1.5, and GNU tar 1.35 ([FINDINGS.md](FINDINGS.md)) |

## Gate

```
make verify.tarsync          # from the repository root; or `make verify` here
make -C crates/tarsync verify-full
```

`verify` (about 30 s on 4 vCPU from a cold build, about 10 s warm) needs no
network and no oracles: it replays the recorded reader verdicts in
`tests/data/oracle-record.tsv` against regenerated archives, checks the six
reader models against the same record, runs the bounded model check over B,
and replays the real corpus from header-only skeletons
(`corpus/real/*.skel.gz`, the blocks tarsync reads with member data elided,
which tarsync never looks at). `verify-full` (about 2 minutes once the
oracle toolchains are installed) builds the six readers, re-runs them over
the whole recorded set and requires byte-identical verdicts, runs them over
every accepted archive of B, checks 1,000,000 random archives against the
models, runs 20,000 fresh random seeds through the real readers with zero
violations allowed, and re-reproduces every finding. `make refetch`
re-downloads real archives and checks them against their sha256, verdicts
and skeletons.

## Layout

- `src/` the verifier: `header.rs` (fields and checksums), `pax.rs`,
  `verify.rs` (the state machine and member rules), `rules.rs`, `gz.rs`,
  `reader.rs`, `bin/tarsync.rs`
- `tests/` the gate; `tests/common/archgen.rs` is the archive generator,
  `tests/common/bounded.rs` the bounded space B, `tests/models/` the six
  executable reader models
- `examples/` `gen`, `listing`, `corpus` and `bounded`, used by the research
  scripts
- `corpus/ambiguous`, `corpus/real`, `corpus/findings`
- `../../research/tarsync/` the oracles (`oracles/`), the differential
  recorder (`record.py`), the real-reader leg of the bounded check
  (`bounded.py`), witness minimizer (`witness.py`), corpus fetch and
  refetch (`corpus/`), and the finding reproducers (`findings/`)
