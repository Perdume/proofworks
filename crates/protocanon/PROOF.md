# protocanon: why the canonical form is a bijection, and the evidence

Two claims, for every schema protocanon accepts (SPEC.md for the value space
`V(M)` and the encoding `enc`):

1. **Bijection.** `enc : V(M) -> C(M)` is a bijection onto the set `C(M)` of
   byte strings `check` calls canonical, with inverse `decode`. So every
   message value has exactly one canonical byte string, and a canonical byte
   string determines its value.
2. **One reading.** Every parser of the differential (FINDINGS.md) accepts
   every canonical byte string and reads it as the same value protocanon
   decodes. (So does every non-canonical one; the difference is malleability,
   not meaning.)

Claim 1 is argued below and checked by property tests on the torture
schemas; claim 2 is empirical (11 pinned parsers, 112,701 inputs).

## 1. Bijection

### 1a. `decode(enc(v)) = v`

By induction on the nesting depth of `v`. `enc(v)` is a sequence of
records, one block per present field, in ascending field-number order.
`decode` reads records left to right and dispatches on the field number:

- singular scalar: exactly one record, written with the field's own wire
  type and a minimal tag; decode keeps the last (only) value, which is the
  value written. Floats and doubles are copied as bit patterns, so NaN
  payloads and signed zeros survive. int32 and enum are sign-extended on
  write and truncated to 32 bits on read; zigzag is an involution on its
  range.
- implicit-presence default: not written; decode leaves the field unset,
  and "unset" and "default" are the same value in `V(M)`.
- singular message: one record holding `enc(sub)`; by induction
  `decode(enc(sub)) = sub` (merging into an absent message is assignment).
- repeated: the elements in order, either one packed record (decode appends
  each element) or one record per element (decode appends each record).
  Decode accepts both forms, so the form chosen by `enc` reads back.
- oneof: only the present member is written; decode sets that member.
- map: one entry per key, each `key value` with both present. Keys are
  distinct, so decode's "later entry with the same key replaces" never
  fires, and the map read back has exactly the written entries. Entry
  order is irrelevant to the value (it only matters for canonicality).
- groups (delimited): `SGROUP enc(sub) EGROUP` with matching numbers;
  decode reads `enc(sub)` up to the matching end-group.

Strings in `V(M)` are valid UTF-8, so decode never rejects them, also where
the schema asks parsers to validate. Required fields are present in `V(M)`.
Depth is at most 99, so no limit is hit. Hence `decode(enc(v)) = v`, and
`enc` is injective (if `enc(v) = enc(w)` then `v = decode(enc(v)) =
decode(enc(w)) = w`).

### 1b. `check(x) = canonical` exactly when `x = enc(decode(x))`

`check` does not run `enc`. Its one-pass scanner (`src/check.rs`) checks
the rules of `src/rules.rs` against the bytes and the schema. The claim is
that these rules pin down every degree of freedom the wire format leaves:

| freedom in the wire format | rule(s) that remove it |
|---|---|
| order of records | field-order |
| how many records a singular field or oneof gets | duplicate-field, oneof-multiple, oneof-reentry |
| whether an implicit default is written | default-value |
| tag form | overlong-tag, tag-too-long, tag-overflow |
| varint form and range | overlong-varint, varint-range, varint-overflow, varint-too-long |
| length form | overlong-length, length-too-long, length-overflow |
| wire type of a declared field | wire-type |
| packed or expanded, empty packed record | packing, empty-packed, packed-partial |
| shape and order of map entries | map-entry, map-entry-extra, map-key-order, map-duplicate-key, merged-map |
| records that are not declared fields | unknown-field |
| values outside `V(M)` | closed-enum-unknown, unverified-utf8, invalid-utf8, missing-required, too-deep |
| framing | truncated, overrun, field-zero, nested-bad-tag, bad-wire-type, group-mismatch, unexpected-end-group, unterminated-group |

(⇐) If `x = enc(v)`, every rule holds by construction of `enc` (each row of
the table is a property `enc` guarantees), so the scanner finds nothing.

(⇒) If the scanner finds nothing, `x` is a sequence of well-framed records
with declared field numbers in non-decreasing order, minimal tags, varints
and lengths, the field's own wire type and packing, at most one record per
singular field and oneof, no implicit default written, map entries exactly
`key value` with keys strictly ascending, and values inside `V(M)`. Then
`decode(x)` succeeds with some `v` in `V(M)`, and `enc(v)` makes the same
choice at every one of those freedoms, record by record, so `enc(v) = x`.
The only repetition the rules allow is the records of one repeated field,
which are contiguous (field-order) and in the order `enc` writes them back.

Together with 1a: `C(M) = enc(V(M))` and `decode` is the inverse of `enc`
on it.

### 1c. Machine check of 1a and 1b

`tests/bijection.rs`, part of `make verify` (numbers from the last run,
RESULTS.md):

- **1a**, 1,000,000 random values of every torture type (proto2, proto3,
  editions 2023; groups, closed enums, packed and expanded repeated,
  oneofs, maps with every key type, extreme integers, NaN payloads,
  4-byte UTF-8): `decode(enc(v)) == v` and the scanner finds no rule in
  `enc(v)`.
- **1b** over every byte string up to 3 bytes for `pc3.Tiny` and
  `pc3.Small` and up to 2 bytes for every other type (34,278,155 inputs),
  and over 1,000,000 mutated encodings (byte flips, inserted and deleted
  bytes, duplicated, swapped and re-encoded records): the scanner reports
  canonical exactly when `decode` succeeds, the value is in `V(M)` and
  `enc(decode(x)) == x`; the scanner reports a malformation exactly when
  `decode` fails, with the same rule; `canonicalize` output is canonical,
  idempotent and (without unknown fields) keeps the value.

The written argument covers every schema; the tests cover the torture
schemas, which exercise every feature the descriptor reader resolves.

## 2. One reading across parsers

`research/protocanon/diff.py` runs 11 parsers (Go generated and dynamicpb,
C++ generated and DynamicMessage, Java generated and DynamicMessage, Python
upb and pure-Python, protobuf-es, protobuf.js, prost; versions pinned in
`research/protocanon/oracles/build.sh`) and protocanon over the same inputs,
and compares the declared fields each parser reads (normalized dump: maps
sorted, NaN payloads collapsed, unknown fields compared apart).

Soundness, required to be 0 violations:

- `canonical` or `non-canonical` ⇒ every parser that supports the type
  accepts, and all read exactly the declared fields protocanon decodes;
- `invalid` ⇒ every parser rejects.

Over 112,701 inputs (3,701 grammar-based edge cases, 109,000 generated:
canonical encodings of random values and 1 to 4 rounds of structural
mutation, seeds in RESULTS.md) there are 0 violations. 49,189 inputs were
canonical; on all of them, all parsers read protocanon's value. Of those,
27,000 come straight from `enc` (mutation rounds 0), which tests claim 2 on
`enc`'s own output rather than on inputs that happen to be canonical.

The committed record (`tests/data/oracle-record.tsv`, 10,895 inputs the
parsers do not split on) is replayed by `tests/oracle_record.rs` in
`make verify` without the parsers, and re-derived byte for byte from the
parsers by `make -C crates/protocanon record` (`verify-full`).

Claim 2 is empirical: it holds for these parser versions and these inputs.
A new parser version can split on a construct protocanon calls canonical;
`make verify-full.protocanon` re-runs the parsers and fails if the record
changes or a fresh seed finds a violation.
