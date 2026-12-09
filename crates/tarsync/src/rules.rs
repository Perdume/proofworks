//! Rejection reasons. Every rule names one construct on which the major tar
//! parsers (GNU tar, CPython `tarfile`, Go `archive/tar`, tar-rs, node-tar)
//! were observed to disagree, or could disagree, about what an archive holds.

use core::fmt;

/// A header field, for error reports.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Field {
    Name,
    Mode,
    Uid,
    Gid,
    Size,
    Mtime,
    Checksum,
    Typeflag,
    Linkname,
    Magic,
    Uname,
    Gname,
    DevMajor,
    DevMinor,
    Prefix,
    /// Bytes the header format leaves unused (must be zero).
    Reserved,
}

impl Field {
    /// Byte range of the field inside the 512-byte header block.
    pub const fn range(self) -> (usize, usize) {
        match self {
            Field::Name => (0, 100),
            Field::Mode => (100, 108),
            Field::Uid => (108, 116),
            Field::Gid => (116, 124),
            Field::Size => (124, 136),
            Field::Mtime => (136, 148),
            Field::Checksum => (148, 156),
            Field::Typeflag => (156, 157),
            Field::Linkname => (157, 257),
            Field::Magic => (257, 265),
            Field::Uname => (265, 297),
            Field::Gname => (297, 329),
            Field::DevMajor => (329, 337),
            Field::DevMinor => (337, 345),
            Field::Prefix => (345, 500),
            Field::Reserved => (500, 512),
        }
    }

    pub const fn name(self) -> &'static str {
        match self {
            Field::Name => "name",
            Field::Mode => "mode",
            Field::Uid => "uid",
            Field::Gid => "gid",
            Field::Size => "size",
            Field::Mtime => "mtime",
            Field::Checksum => "chksum",
            Field::Typeflag => "typeflag",
            Field::Linkname => "linkname",
            Field::Magic => "magic",
            Field::Uname => "uname",
            Field::Gname => "gname",
            Field::DevMajor => "devmajor",
            Field::DevMinor => "devminor",
            Field::Prefix => "prefix",
            Field::Reserved => "reserved",
        }
    }
}

macro_rules! rules {
    ($( $(#[doc = $doc:literal])* $v:ident = $code:literal, $name:literal; )*) => {
        /// Why an archive was rejected. Codes are stable across versions.
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
        pub enum Rule {
            $( $(#[doc = $doc])* $v, )*
        }

        impl Rule {
            /// Every rule, in code order.
            pub const ALL: &'static [Rule] = &[ $( Rule::$v, )* ];

            /// Stable short code, e.g. `H02`.
            pub const fn code(self) -> &'static str {
                match self { $( Rule::$v => $code, )* }
            }

            /// Stable kebab-case name, e.g. `checksum-signed`.
            pub const fn name(self) -> &'static str {
                match self { $( Rule::$v => $name, )* }
            }

            /// One-paragraph explanation: the construct and how parsers split on it.
            pub fn explain(self) -> &'static str {
                match self { $( Rule::$v => concat!($( $doc, "\n" ),*), )* }
            }

            /// Look a rule up by code or name.
            pub fn parse(s: &str) -> Option<Rule> {
                Rule::ALL.iter().copied().find(|r| r.code().eq_ignore_ascii_case(s) || r.name() == s)
            }

            /// True for the path-safety rules of [`crate::Policy`], which go
            /// beyond parser disagreement.
            pub const fn is_policy(self) -> bool {
                self.code().as_bytes()[0] == b'P'
            }
        }
    };
}

rules! {
    /// The input length is not a multiple of 512, so it ends inside a block.
    /// Parsers differ on whether a short final block is an error or EOF.
    PartialBlock = "S01", "partial-block";
    /// A member's declared data runs past the end of the input.
    TruncatedData = "S02", "truncated-data";
    /// The input ends without the two zero blocks that mark the end of an
    /// archive. Appending to such an archive extends it silently.
    MissingEndMarker = "S03", "missing-end-marker";
    /// One zero block followed by a non-zero block. CPython and GNU tar stop at
    /// the first zero block, node-tar keeps reading, Go reports an error.
    LoneZeroBlock = "S04", "lone-zero-block";
    /// A block after the end marker passes the header checksum. Readers that
    /// go on past the end marker (`tar --ignore-zeros`, readers of
    /// concatenated archives) list it as a member; the others stop. Other
    /// bytes after the end marker (stale buffer contents, padding) are
    /// accepted.
    DataAfterEnd = "S05", "data-after-end";
    /// The first block is a v7 header (no ustar or GNU magic) that starts
    /// with a compression signature (compress, gzip, bzip2, lzip, lzma, lzop,
    /// xz or zstd; the name `]` is the lzma one). GNU tar sniffs the first
    /// block, runs the decompressor on the archive and fails; the other
    /// readers read it as tar.
    CompressionMagic = "S06", "compression-magic";

    /// The stored checksum is not the unsigned byte sum of the header.
    /// Lenient readers (node-tar) skip such a block and resynchronize inside
    /// member data, where a planted header becomes a member.
    ChecksumMismatch = "H01", "checksum-mismatch";
    /// The stored checksum matches only the historical signed-char sum.
    /// GNU tar, CPython and Go accept it, node-tar rejects the header and
    /// resynchronizes inside the member data.
    ChecksumSigned = "H02", "checksum-signed";
    /// A numeric field is not plain octal (optional leading spaces, digits,
    /// then only NUL/space), positive base-256 below 2^53 where GNU allows
    /// it, or all-NUL where real writers leave it empty (uid, gid, mtime,
    /// devmajor, devminor); or the checksum field fills all eight bytes
    /// without a NUL or space terminator; or the size field has a space after
    /// its NUL terminator (node-tar 8 fails the archive). Parsers disagree on leading NULs,
    /// garbage after the terminator, `+` signs and on which high bit marks
    /// base-256; node-tar reads numbers as JavaScript doubles and drops a
    /// member whose base-256 value is 2^53 or more, and reads the checksum
    /// as twelve bytes, into the typeflag and link name.
    NumericField = "H03", "numeric-field";
    /// A string field has non-NUL bytes after its NUL terminator. The one
    /// exception is the star/node-tar layout of the POSIX prefix field
    /// (atime and ctime in octal at 476..500), which node-tar writes and GNU
    /// tar parses; other bytes there make GNU tar fail.
    StringField = "H04", "string-field";
    /// `magic`/`version` is none of POSIX `ustar\0` `00`, GNU `ustar ` ` \0`,
    /// old ustar `ustar\0` `\0\0`, or all-zero v7. Readers decide prefix and
    /// GNU fields from this.
    Magic = "H05", "magic";
    /// Bytes the header format leaves unused are not zero: 500..512 in POSIX
    /// headers (Go switches to the star layout on `tar\0` at 508), 345..512
    /// in GNU, old-ustar and v7 headers (CPython reads 345.. as a path prefix
    /// whatever the magic, Go reads GNU atime/ctime there or nothing), and
    /// 257..329 in v7 headers.
    ReservedBytes = "H06", "reserved-bytes";
    /// A typeflag outside `0 \0 1 2 3 4 5 6 x g L K`. Contiguous files,
    /// GNU sparse/volume/dumpdir/multivolume and vendor types are handled
    /// differently by every reader.
    UnsupportedType = "H07", "unsupported-type";
    /// `mode` has file-type bits that contradict the typeflag. Go's
    /// `FileInfo().Mode()` trusts the mode bits, everything else the typeflag.
    ModeTypeBits = "H08", "mode-type-bits";
    /// A character or block device with non-zero device numbers in a GNU
    /// header. node-tar reads device numbers only from POSIX ustar headers.
    DeviceNumbers = "H09", "device-numbers";
    /// A pax `x` or GNU `L`/`K` header with v7 or old-ustar magic. tar-rs
    /// applies extension headers only under POSIX or GNU magic and otherwise
    /// returns them as ordinary entries, ignoring the long name or pax path;
    /// every other reader applies them.
    ExtensionMagic = "H10", "extension-magic";

    /// The resolved member name is empty, or an extension header (`x`, `g`,
    /// `L`, `K`) has an empty name field. node-tar 7 drops any header without
    /// a name as invalid, losing the path an extension header carries, and
    /// reads its data blocks as headers.
    EmptyName = "M01", "empty-name";
    /// A name or link target is not valid UTF-8. node-tar decodes it lossily
    /// (U+FFFD), byte-oriented readers keep the bytes.
    NotUtf8 = "M02", "not-utf8";
    /// A non-directory name ends in `/`. CPython and Go turn a `\0`-typed
    /// entry with a trailing slash into a directory, GNU tar does so for `0`.
    TrailingSlash = "M03", "trailing-slash";
    /// A link, device, directory or FIFO declares a non-zero size. tar-rs
    /// skips that many data bytes, CPython and Go skip none, so the data is
    /// parsed as headers by one side only.
    SizeOnNonFile = "M04", "size-on-non-file";
    /// A non-link member carries a link target (linkname, pax `linkpath` or
    /// GNU `K`), or a GNU `L`/`K` header has a link name field. node-tar 7
    /// rejects the header and resynchronizes.
    LinkOnNonLink = "M05", "link-on-non-link";
    /// A hard or symbolic link has an empty target, or an empty link name
    /// field with the target given only by a pax `linkpath` or GNU `K`
    /// header. node-tar 7 validates links on the header field alone, drops
    /// such a member and applies its pending long name and target to the
    /// member after it.
    EmptyLinkTarget = "M06", "empty-link-target";
    /// An absolute member path or hard link target. GNU tar strips the
    /// leading `/` and extracts somewhere else than the listing says;
    /// other readers keep it.
    AbsolutePath = "M07", "absolute-path";
    /// A `..` component in a member path or hard link target. GNU tar refuses
    /// the member (or strips the prefix), CPython's `data` filter refuses,
    /// the listing readers keep it.
    ParentComponent = "M08", "parent-component";
    /// A uid or gid, in the header or in a pax record, above 4294967295.
    /// GNU tar refuses the archive (its uid_t and gid_t are 32 bits wide,
    /// and it checks the header field even when a pax record overrides it);
    /// node-tar rounds or drops values above 2^53.
    OwnerRange = "M09", "owner-range";

    /// A pax extended header record is malformed: length not a canonical
    /// decimal, length not matching the record, missing `=` or newline, empty
    /// key, a key that starts with a space or tab (GNU tar skips the blanks,
    /// node-tar 8 drops the record), or bytes after the last record.
    PaxSyntax = "X01", "pax-syntax";
    /// The same key appears twice in one pax header. Readers keep the first or
    /// the last one.
    PaxDuplicateKey = "X02", "pax-duplicate-key";
    /// A pax record with an empty value, which POSIX defines as "delete the
    /// key" and readers implement differently.
    PaxEmptyValue = "X03", "pax-empty-value";
    /// A pax value that one reader rejects and another accepts: non-decimal
    /// size/uid/gid, `+`/`_`/space in numbers, NUL in a path.
    PaxBadValue = "X04", "pax-bad-value";
    /// A pax key that changes interpretation in only some readers:
    /// `hdrcharset`, `GNU.sparse.*`.
    PaxUnsupportedKey = "X05", "pax-unsupported-key";
    /// pax `size` differs from the header size field. Readers disagree on
    /// which wins (CVE-2025-62518, CVE-2026-33055).
    PaxSizeMismatch = "X06", "pax-size-mismatch";
    /// A global (`g`) pax header sets a key that identifies members (path,
    /// size, link, owner, times). CPython, GNU and node apply it to later
    /// members, Go and tar-rs return it as an entry and ignore it.
    GlobalOverride = "X07", "global-override";
    /// Two `x`, two `L` or two `K` headers before one member. Readers merge,
    /// replace or apply them to different headers.
    MetaRepeated = "X08", "meta-repeated";
    /// A pax `x` header and a GNU `L`/`K` header before the same member.
    /// Readers disagree on precedence and on which header the pax
    /// record applies to (CVE-2026-53655).
    MetaMixed = "X09", "meta-mixed";
    /// An `x`/`L`/`K` header not followed by a member header, or a global
    /// `g` header with no member after it before the end marker (CPython
    /// reads the next header as part of the `g` one and fails on the end
    /// marker; the other readers ignore the header).
    MetaDangling = "X10", "meta-dangling";
    /// An extension header's data is larger than 64 KiB. Go and node-tar cap
    /// such headers at 1 MiB, others do not.
    MetaTooLarge = "X11", "meta-too-large";
    /// GNU `L`/`K` data is not the name followed by exactly one NUL. tar-rs
    /// strips one NUL, the others cut at the first NUL.
    LongNameFormat = "X12", "longname-format";
    /// A global header between an `x`/`L`/`K` header and its member.
    GlobalInsideMeta = "X13", "global-inside-meta";
    /// A pax value contains a newline. Records are length-delimited, but
    /// tar-rs splits them at newlines and then ignores the `size`, `uid`
    /// and `gid` records that follow, while every other reader applies them.
    PaxNewline = "X14", "pax-newline";

    /// Policy: a backslash in a path or link target, a separator for
    /// node-tar and others on Windows.
    Backslash = "P01", "backslash";
    /// Policy: two members with the same normalized path; which one ends up
    /// on disk depends on the extractor.
    DuplicatePath = "P02", "duplicate-path";
    /// Policy: a hard link whose target is not an earlier regular file of the
    /// archive. GNU tar links to whatever is on disk.
    HardlinkTarget = "P03", "hardlink-target";
    /// Policy: a member below a path that an earlier member made a symlink.
    ThroughSymlink = "P04", "through-symlink";
}

/// An archive was rejected: what, where, and in which header field.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Ambiguity {
    pub rule: Rule,
    /// Byte offset of the block (header or data) where the problem was found.
    pub offset: u64,
    pub field: Option<Field>,
}

impl Ambiguity {
    pub(crate) const fn at(rule: Rule, offset: u64) -> Self {
        Ambiguity { rule, offset, field: None }
    }
    pub(crate) const fn field(rule: Rule, offset: u64, field: Field) -> Self {
        Ambiguity { rule, offset, field: Some(field) }
    }
}

impl fmt::Display for Ambiguity {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} {} at offset {}", self.rule.code(), self.rule.name(), self.offset)?;
        if let Some(field) = self.field {
            write!(f, " (field {})", field.name())?;
        }
        Ok(())
    }
}

#[cfg(feature = "std")]
impl std::error::Error for Ambiguity {}
