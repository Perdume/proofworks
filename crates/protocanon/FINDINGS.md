# protocanon: what the differential found (public part)

Eleven pinned protobuf parsers read the same 112,701 inputs
(RESULTS.md). This file has what is safe to publish: aggregate numbers per
rule and documented behavior. Parser-specific reproducers for splits that
let one byte string mean different things to different parsers are kept
out of this public repository under the project's disclosure rule, and are
reported upstream only after review.

## Parsers

| letter | parser | version |
|---|---|---|
| g, G | Go protobuf, generated code and `dynamicpb` | v1.36.12 |
| c, C | C++ protobuf, generated code and `DynamicMessage` | 36.2 |
| j, J | Java protobuf, generated code and `DynamicMessage` | 4.36.2 |
| u, p | Python protobuf, upb and pure-Python backends | 7.36.2 |
| e | protobuf-es (`@bufbuild/protobuf`) | 2.17.0 |
| s | protobuf.js | 8.8.1 |
| r | prost | 0.14.6 |

prost has no editions support at this version; it skips `pce.*` inputs.

## How often the parsers disagree

Of 112,701 inputs, the parsers all accepted and read the same declared
fields on 65,026, all rejected 38,111, and split on 9,564: 6,866 where some
accepted and some rejected, 2,698 where all that accepted read different
values. A further 5,492 agreed on the declared fields but kept unknown
fields differently, and 2,940 differed only in a NaN payload.

Every one of the 9,564 splits got the verdict `ambiguous`. Splits by the
first rule protocanon reports (one input counts once):

| rule | split inputs | distinct ways the parsers split |
|---|---:|---:|
| wire-type | 2,326 | 29 |
| overlong-tag | 1,567 | 37 |
| missing-required | 1,224 | 12 |
| map-duplicate-key | 1,155 | 10 |
| overrun | 1,092 | 2 |
| unverified-utf8 | 913 | 17 |
| varint-overflow | 319 | 11 |
| closed-enum-unknown | 237 | 20 |
| merged-map | 231 | 8 |
| unexpected-end-group | 137 | 2 |
| map-entry-extra | 76 | 8 |
| tag-overflow | 70 | 13 |
| too-deep | 61 | 5 |
| length-too-long | 48 | 2 |
| tag-too-long | 43 | 6 |
| varint-too-long | 32 | 5 |
| length-overflow | 14 | 2 |
| nested-bad-tag | 9 | 2 |
| packed-partial | 4 | 1 |
| oneof-reentry | 4 | 1 |
| unterminated-group | 2 | 1 |

No input under a `non-canonical` or `invalid` rule split the parsers. The
`non-canonical` rules (field-order, duplicate-field, oneof-multiple,
unknown-field, default-value, overlong-varint, overlong-length,
varint-range, packing, empty-packed, map-entry, map-key-order) cover 15,477
inputs that every parser read the same way; those are the malleability
cases: the same message in another byte string, harmless to parse but
unsafe to sign or hash.

## Documented behavior behind some splits

These are design decisions of the parsers, not defects:

- **Closed enums.** proto2 enums are closed: a value the enum does not
  declare goes to the unknown fields. Go protobuf treats every enum as open
  (listed under known issues in the protobuf.dev enum guide), and prost
  stores enum fields as plain `i32`, so both keep the value in the field.
- **Required fields.** Not every parser checks `required` fields when
  parsing; some leave the check to a separate call or do not have one.
- **Depth.** Nesting limits differ: protobuf-es rejects 100 nested messages,
  C++, Java and Python 101, Go 10,001. protocanon's default limit (99) is
  the deepest nesting all of them read.
- **Unknown fields and NaN.** Parsers differ in whether they keep unknown
  fields and in how they re-encode them; JavaScript does not carry float32
  NaN payloads. protocanon's canonical form has no unknown fields and keeps
  NaN bit patterns.

## Over-caution

14,233 inputs (12.6%) got `ambiguous` although the parsers agreed on them:
rules are classified per rule, not per input, so an overlong tag is
ambiguous even when, for a particular input, every parser happens to read it
the same way. This never makes a verdict wrong, only less precise.
