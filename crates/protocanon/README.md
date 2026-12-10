# protocanon

Is this protobuf byte string the one canonical encoding of its message, and
do the major parsers all read it the same way? Given a schema (a
`FileDescriptorSet`) and a message type, protocanon sorts any byte string
into one of four verdicts and names the rule behind it:

| verdict | meaning |
|---|---|
| `canonical` | the one encoding of its message value; every parser of the differential reads it as that value |
| `non-canonical` | a message every parser reads the same way, written in another form: signing or hashing these bytes is malleable |
| `ambiguous` | bytes that parsers are known to read differently (or to accept and reject differently) |
| `invalid` | not a message of this type |

The same message can be written as many byte strings (field order,
duplicate fields, overlong varints, packed or not, map entry order, unknown
fields, ...). Systems that sign, hash or deduplicate protobuf bytes need one
form; Cosmos SDK specified one in ADR-027 and enforces part of it in Go.
protocanon is a schema-driven checker for that form, with no generated code
and no dependencies, plus the parts ADR-027 leaves open: maps, groups,
editions, closed enums, and the constructs on which real parsers disagree.
Those were found by running eleven pinned parsers (Go, C++, Java and Python
in two variants each, protobuf-es, protobuf.js, prost) over 112,701 inputs:
9,564 split them, and protocanon calls every one of those ambiguous
([FINDINGS.md](FINDINGS.md)).

- `no_std` + `alloc`, zero dependencies, `#![forbid(unsafe_code)]`, builds
  for `wasm32-unknown-unknown`.
- Reads the schema from a `FileDescriptorSet` with its own bootstrap reader;
  proto2, proto3 and editions 2023/2024 features.
- One pass, no value tree for the verdict; about 80 MB/s on small random
  messages and 160 MB/s on `descriptor.proto`'s own set (4 vCPU Xeon
  2.3 GHz, one core; `cargo run --release --example bench`).

## Use

```rust
use protocanon::{Limits, Verdict};

let schema = protocanon::parse_descriptor_set(&set_bytes)?;
let ty = schema.message_index("pkg.Msg").unwrap();
match protocanon::check(&schema, ty, &bytes, Limits::default()).verdict {
    Verdict::Canonical => {}                        // sign / hash / store as is
    Verdict::NonCanonical(f) => {                   // same message, other bytes
        let canon = protocanon::canonicalize(&schema, ty, &bytes, Limits::default(), false)?;
    }
    Verdict::Ambiguous(f) | Verdict::Invalid(f) => {
        return Err(format!("{} at byte {}", f.rule.code(), f.offset).into());
    }
}
```

`canonicalize` refuses ambiguous and invalid input, and input with unknown
fields unless `drop_unknown` is set (the canonical form has none).
`check(...).scan` lists every rule the bytes break, not just the first.

## Command line

```sh
protoc --include_imports --descriptor_set_out=set.pb my.proto
protocanon check --descriptor set.pb --type pkg.Msg msg.bin           # verdict, first rule
protocanon check --descriptor set.pb --type pkg.Msg --json msg.bin    # findings as JSON lines
protocanon canonicalize --descriptor set.pb --type pkg.Msg msg.bin > canon.bin
protocanon dump --descriptor set.pb --type pkg.Msg msg.bin            # decoded value
protocanon rules                                                      # every rule and its verdict
```

`--hex` reads and writes hex instead of raw bytes. Exit status 0 when every
input is canonical, 1 when one is not, 2 on usage or I/O errors.

## Rules

`protocanon rules` prints all 38. In short:

- **non-canonical**: field-order, duplicate-field, oneof-multiple,
  unknown-field, default-value, overlong-varint, overlong-length,
  varint-range, packing, empty-packed, map-entry, map-key-order;
- **ambiguous**: overlong-tag, tag-too-long, tag-overflow, wire-type,
  closed-enum-unknown, unverified-utf8, map-entry-extra, map-duplicate-key,
  merged-map, oneof-reentry, length-too-long, length-overflow,
  varint-overflow, varint-too-long, overrun, packed-partial, too-deep,
  unexpected-end-group, unterminated-group, nested-bad-tag,
  missing-required;
- **invalid**: truncated, field-zero, bad-wire-type, group-mismatch,
  invalid-utf8.

The canonical form is specified in [SPEC.md](SPEC.md); why it is a
bijection and how that is checked is in [PROOF.md](PROOF.md).

## What is proven, what is tested

- **Bijection** (PROOF.md §1): every message value has exactly one canonical
  byte string, and `check` says canonical exactly for those. Written
  argument, plus `make verify`: 1,000,000 random values round-trip; every
  byte string up to 3 bytes (34,278,155) and 1,000,000 mutated encodings
  satisfy "rule checker says canonical ⇔ `encode(decode(x)) == x`".
- **One reading** (PROOF.md §2): on 112,701 inputs, 0 soundness violations:
  canonical and non-canonical verdicts only where all eleven parsers read
  protocanon's value, invalid only where all reject. This is empirical and
  pinned to the parser versions in [FINDINGS.md](FINDINGS.md);
  `make verify-full.protocanon` re-runs them.

## Gate

`make verify.protocanon` (about 20 s): hygiene, wasm32 build, and the
tests above plus the oracle record replay, a minimal example per rule,
1,000,000 random byte strings and 200,000 broken descriptor sets without a
panic. `make verify-full.protocanon` builds the eleven parsers
(`research/protocanon/oracles/build.sh`; Go, Java, Python, Node, CMake, a
C++ compiler and network on first run), checks that they reproduce the
committed record byte for byte, and runs a fresh seed. Numbers:
[RESULTS.md](RESULTS.md).

## Limits

- Extensions are treated as unknown fields.
- Default depth limit 99 (`--max-depth`), the deepest nesting every parser
  of the differential reads.
- "Every parser reads it the same way" means the eleven pinned ones; other
  implementations can differ.

License: MIT OR Apache-2.0.
