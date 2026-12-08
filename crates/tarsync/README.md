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

This is a tested claim, not a proof. It rests on the differential run below,
on the readers' pinned versions, and on the rules being conservative where
the run found no split. tarsync also rejects 3,786 generated archives on
which the six readers agreed; those are the price of simple rules.

## Rules

`tarsync explain` prints each rule with the reader split behind it.

| code | name | | code | name |
|---|---|---|---|---|
| S01 | partial-block | | M01 | empty-name |
| S02 | truncated-data | | M02 | not-utf8 |
| S03 | missing-end-marker | | M03 | trailing-slash |
| S04 | lone-zero-block | | M04 | size-on-non-file |
| S05 | data-after-end | | M05 | link-on-non-link |
| H01 | checksum-mismatch | | M06 | empty-link-target |
| H02 | checksum-signed | | M07 | absolute-path |
| H03 | numeric-field | | M08 | parent-component |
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
| soundness: generated archives (10,935 bounded-exhaustive + 20,000 random) run through all six readers | 8,717 accepted, 0 accepted archives read differently by any reader; all 18,432 reader splits rejected |
| soundness on seeds never recorded (`make fresh FRESH_N=100000 FRESH_SEED=2000000`) | 41,743 of 100,000 accepted, 0 read differently by any reader |
| real archives: crates.io 400, npm 400, PyPI 300, Debian 200, GNU 99, Docker Hub layers 60, local writers 9 | 1,464 of 1,468 accepted by the ambiguity rules; the 4 rejections are real reader splits ([corpus/real/REJECTED.md](corpus/real/REJECTED.md)) |
| strict policy on the same archives | 1,459 accepted; 5 more rejected for P02 (the same path stored twice) |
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
`tests/data/oracle-record.tsv` against regenerated archives, and the real
corpus from header-only skeletons (`corpus/real/*.skel.gz`, the blocks
tarsync reads with member data elided, which tarsync never looks at).
`verify-full` (about 90 s once the oracle toolchains are installed) builds
the six readers, re-runs them over the whole recorded set and requires
byte-identical verdicts, runs 20,000 fresh random seeds with zero violations
allowed, and re-reproduces every finding. `make refetch`
re-downloads real archives and checks them against their sha256, verdicts
and skeletons.

## Layout

- `src/` the verifier: `header.rs` (fields and checksums), `pax.rs`,
  `verify.rs` (the state machine and member rules), `rules.rs`, `gz.rs`,
  `reader.rs`, `bin/tarsync.rs`
- `tests/` the gate; `tests/common/archgen.rs` is the archive generator
- `examples/` `gen`, `listing` and `corpus`, used by the research scripts
- `corpus/ambiguous`, `corpus/real`, `corpus/findings`
- `../../research/tarsync/` the oracles (`oracles/`), the differential
  recorder (`record.py`), witness minimizer (`witness.py`), corpus fetch and
  refetch (`corpus/`), and the finding reproducers (`findings/`)
