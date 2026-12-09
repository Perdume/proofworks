//! Rule codes: every way a byte string can fail to be the canonical
//! encoding of a message, and every way it can fail to be a message at all.

/// What a [`Rule`] means for the bytes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Class {
    /// The bytes encode a message, but not in its one canonical form. Every
    /// parser in the differential reads the same message from them.
    NonCanonical,
    /// Parsers in the differential are known to read such bytes differently
    /// (different values, or some accept and some reject).
    Ambiguous,
    /// The bytes are not a message of this type (truncated, bad wire type,
    /// invalid UTF-8 in a verified string, missing required field, ...).
    /// Every parser in the differential rejects them.
    Invalid,
}

macro_rules! rules {
    ($( $v:ident = $code:literal, $class:ident, $doc:literal; )*) => {
        /// One rule. [`Rule::code`] is the stable name used in reports.
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
        pub enum Rule { $( #[doc = $doc] $v, )* }

        impl Rule {
            /// Every rule, in declaration order.
            pub const ALL: &'static [Rule] = &[ $( Rule::$v, )* ];

            /// Stable kebab-case name.
            pub fn code(self) -> &'static str {
                match self { $( Rule::$v => $code, )* }
            }

            /// The class recorded for this rule (see `FINDINGS.md`).
            pub fn class(self) -> Class {
                match self { $( Rule::$v => Class::$class, )* }
            }

            /// One-line description.
            pub fn describe(self) -> &'static str {
                match self { $( Rule::$v => $doc, )* }
            }

            /// Looks a rule up by its code.
            pub fn from_code(code: &str) -> Option<Rule> {
                match code { $( $code => Some(Rule::$v), )* _ => None }
            }
        }
    };
}

rules! {
    FieldOrder = "field-order", NonCanonical, "fields are not in ascending field-number order";
    DuplicateField = "duplicate-field", NonCanonical, "a singular (or packed) field is written more than once";
    OneofMultiple = "oneof-multiple", NonCanonical, "more than one member of a oneof is written";
    OneofReentry = "oneof-reentry", Ambiguous, "a message member of a oneof is written again after another member replaced it (some parsers merge into the replaced value)";
    UnknownField = "unknown-field", NonCanonical, "a field number the schema does not declare (unknown fields are kept by some parsers and dropped by others)";
    DefaultValue = "default-value", NonCanonical, "an implicit-presence field is written with its default value";
    OverlongTag = "overlong-tag", Ambiguous, "a tag varint is longer than needed (at most 5 bytes)";
    OverlongVarint = "overlong-varint", NonCanonical, "a value varint is longer than needed";
    OverlongLength = "overlong-length", NonCanonical, "a length prefix is longer than needed (at most 5 bytes)";
    VarintRange = "varint-range", NonCanonical, "a varint carries bits outside its type (int32/enum not sign-extended to 64 bits, uint32/sint32 above 32 bits, bool above 1)";
    Packing = "packing", NonCanonical, "a repeated scalar is written packed where the schema says expanded, or the reverse";
    EmptyPacked = "empty-packed", NonCanonical, "a packed record with no elements";
    WireType = "wire-type", Ambiguous, "a declared field arrives with a wire type that does not fit its type (parsers treat the record as an unknown field)";
    ClosedEnumUnknown = "closed-enum-unknown", Ambiguous, "a closed enum field holds a value the enum does not declare (parsers move it to the unknown fields)";
    UnverifiedUtf8 = "unverified-utf8", Ambiguous, "a string field without UTF-8 validation holds bytes that are not valid UTF-8";
    MapEntry = "map-entry", NonCanonical, "a map entry is not exactly its key then its value (a missing, repeated or reordered key or value)";
    MapEntryExtra = "map-entry-extra", Ambiguous, "a map entry holds a field other than its key and value, or a key or value with the wrong wire type (some parsers drop the entry)";
    MapKeyOrder = "map-key-order", NonCanonical, "map entries are not in ascending key order";
    MapDuplicateKey = "map-duplicate-key", Ambiguous, "two entries of one map have the same key";
    TagTooLong = "tag-too-long", Ambiguous, "a tag varint longer than 5 bytes";
    LengthTooLong = "length-too-long", Ambiguous, "a length prefix longer than 5 bytes";
    VarintOverflow = "varint-overflow", Ambiguous, "the tenth byte of a varint carries bits above bit 63";
    TooDeep = "too-deep", Ambiguous, "messages and groups nest deeper than the depth limit";
    MergedMap = "merged-map", Ambiguous, "a singular message field whose type holds a map (at any depth) is written more than once; parsers that keep map entries as a list keep both entries of a key after merging";
    Truncated = "truncated", Invalid, "the input ends inside a record";
    Overrun = "overrun", Ambiguous, "a value or length runs past the end of its enclosing length-delimited payload (some parsers read on into the bytes that follow)";
    VarintTooLong = "varint-too-long", Ambiguous, "a varint longer than 10 bytes (some parsers read on past the tenth byte)";
    TagOverflow = "tag-overflow", Ambiguous, "a tag varint whose value does not fit in 32 bits";
    FieldZero = "field-zero", Invalid, "field number 0";
    NestedBadTag = "nested-bad-tag", Ambiguous, "field number 0 or wire type 6 or 7 inside a map entry or a skipped group (some parsers skip such a tag there instead of rejecting it)";
    BadWireType = "bad-wire-type", Invalid, "wire type 6 or 7";
    UnexpectedEndGroup = "unexpected-end-group", Ambiguous, "an end-group tag outside a group";
    GroupMismatch = "group-mismatch", Invalid, "an end-group tag whose field number differs from its start-group tag";
    UnterminatedGroup = "unterminated-group", Ambiguous, "a group without its end-group tag";
    LengthOverflow = "length-overflow", Ambiguous, "a length prefix of 2^31 or more";
    PackedPartial = "packed-partial", Ambiguous, "a packed fixed-width record whose length is not a multiple of the width";
    InvalidUtf8 = "invalid-utf8", Invalid, "a string field with UTF-8 validation holds bytes that are not valid UTF-8";
    MissingRequired = "missing-required", Ambiguous, "a required field is not set";
}

impl Rule {
    /// Does the rule make the bytes not a message (as opposed to a
    /// non-canonical encoding of one)? Independent of [`Rule::class`],
    /// which records what the differential found.
    pub fn is_malformed(self) -> bool {
        matches!(
            self,
            Rule::Truncated
                | Rule::Overrun
                | Rule::VarintTooLong
                | Rule::TagOverflow
                | Rule::FieldZero
                | Rule::NestedBadTag
                | Rule::BadWireType
                | Rule::UnexpectedEndGroup
                | Rule::GroupMismatch
                | Rule::UnterminatedGroup
                | Rule::LengthOverflow
                | Rule::PackedPartial
                | Rule::InvalidUtf8
                | Rule::MissingRequired
                | Rule::TooDeep
        )
    }
}

/// A rule broken at a byte offset.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Finding {
    pub rule: Rule,
    /// Offset of the record (tag) or value where the rule was broken.
    pub offset: usize,
}
