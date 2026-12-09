# protocanon canonical form

This is the encoding `protocanon` accepts as canonical, and the value space
it is a bijection onto. It follows the deterministic-serialization
conventions of Cosmos SDK ADR-027 ("Deterministic Protobuf Serialization")
and fills in what ADR-027 leaves open (maps, groups, editions features,
unknown fields, NaN, depth). `src/encode.rs` is this document as code; the
rule names in brackets are the ones `protocanon rules` lists and
`src/rules.rs` defines.

## 1. Values

A value of message type `M` is a finite map from the fields declared in `M`
to field values:

- singular field with explicit presence (proto2 `optional`/`required`,
  proto3 `optional`, message fields, oneof members, editions
  `field_presence = EXPLICIT | LEGACY_REQUIRED`): absent, or one scalar /
  message value;
- singular field with implicit presence (proto3 plain, editions
  `field_presence = IMPLICIT`): a scalar value; the default (0, false, empty
  string or bytes, enum 0) is the same as absent;
- repeated field: a finite sequence of values (order matters);
- map field: a finite map from keys to values (order does not matter; at
  most one entry per key);
- oneof: at most one member present.

Scalar values are the obvious ones, with these normalizations:

| type | value |
|---|---|
| int32, sint32, sfixed32, enum | a signed 32-bit integer |
| int64, sint64, sfixed64 | a signed 64-bit integer |
| uint32, fixed32 | an unsigned 32-bit integer |
| uint64, fixed64 | an unsigned 64-bit integer |
| bool | false or true |
| float, double | a bit pattern (every NaN payload and both zeros are distinct values) |
| string | a byte string that is valid UTF-8 (also where the schema does not ask parsers to validate) |
| bytes | a byte string |
| closed enum | one of the numbers the enum declares |

Every `required` (or editions `LEGACY_REQUIRED`) field of a present message
is present. The value space has no unknown fields. Values nest at most 99 levels (the
top-level message is level 0; a message, group or map entry at level 100 is
out of range).

## 2. Encoding

The canonical encoding `enc(v)` of a value `v` of type `M` is the
concatenation, in ascending field-number order [field-order], of one block
per present field:

1. **Tags** are `(number << 3) | wire_type` as a minimal varint
   [overlong-tag]. The wire type is the one the field's type calls for:
   VARINT for integer, bool and enum types, I32 for fixed32, sfixed32 and
   float, I64 for fixed64, sfixed64 and double, LEN for string, bytes,
   messages encoded as length-prefixed, packed records and map entries, and
   SGROUP/EGROUP for groups (proto2 `group`, editions
   `message_encoding = DELIMITED`) [wire-type].
2. **Varints** are minimal [overlong-varint]. int32 and enum values are
   sign-extended to 64 bits (a negative value takes 10 bytes); uint32 and
   sint32 carry at most 32 bits, bool is 0 or 1 [varint-range]. sint32 and
   sint64 are zigzag-encoded.
3. **Lengths** are minimal varints [overlong-length] counting exactly the
   bytes of the payload.
4. **Singular fields** are written once [duplicate-field]. Implicit-presence
   fields equal to their default are omitted [default-value]. A oneof writes
   only its present member [oneof-multiple].
5. **Repeated scalar fields** (numeric, bool, enum) are written as one packed
   LEN record if the field is packed (proto3 default, proto2
   `[packed = true]`, editions `repeated_field_encoding = PACKED`), else as
   one record per element [packing]. An empty repeated field writes nothing
   (no empty packed record) [empty-packed]. Repeated string, bytes and
   message fields always write one record per element.
6. **Messages** are written as `tag len enc(sub)` (LEN) or as
   `SGROUP enc(sub) EGROUP` for delimited fields, with the field's own number
   in both group tags.
7. **Map fields** write one LEN record per entry, entries in ascending key
   order [map-key-order]: signed integers by numeric value, unsigned integers
   by value, bool false before true, strings by their UTF-8 bytes. Each
   entry is a message of exactly two fields, the key (field 1) and then the
   value (field 2), both always written, even when they hold the default
   [map-entry]. A message-typed value is written even when empty. Map
   entries never use the delimited encoding.

## 3. What is not canonical, and why the line falls where it does

`check` sorts every byte string into four verdicts. The split between
non-canonical and ambiguous comes from the differential (FINDINGS.md):

- **non-canonical**: the bytes decode, every parser of the differential reads
  the same declared fields, but the bytes are not `enc` of that value. The
  rules are the bracketed ones above plus [unknown-field] (the value space
  has no unknown fields, and parsers disagree on keeping them).
- **ambiguous**: a construct parsers of the differential were seen to read
  differently, or to accept and reject differently (`protocanon rules` lists
  them as `ambiguous`). Examples: an overlong tag, a field with a wire type
  that does not fit, a closed-enum value the enum does not declare, a map
  entry with an extra field, two map entries with the same key, a value or
  length that runs past its enclosing payload. These have no canonical form:
  `canonicalize` refuses them, because there is no one message to write.
- **invalid**: every parser rejects (truncated input, field 0, wire type 6
  or 7, mismatched end-group, invalid UTF-8 where the schema validates).

A rule is classified ambiguous as soon as one input under it splits the
parsers; it stays ambiguous for inputs where they happen to agree. That makes
the verdict conservative (some inputs the parsers all read the same way are
called ambiguous) and never wrong in the other direction (tested on 112,701
inputs, RESULTS.md).

## 4. Schema input

The schema is a `FileDescriptorSet` (protoc `--descriptor_set_out`
`--include_imports`, or `buf build -o`). protocanon parses it with its own
bootstrap reader of `descriptor.proto` (no generated code, no dependencies)
and resolves features: proto2 and proto3 syntax and editions 2023/2024
(`field_presence`, `enum_type`, `repeated_field_encoding`,
`utf8_validation`, `message_encoding`, file / message / field inheritance).
Extensions are read as unknown fields (the canonical form has none).
