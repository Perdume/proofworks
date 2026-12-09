//! The rules, the parsers they protect, and the parser split behind each one.
//!
//! A rule is either *framing* (multiguard itself has no single reading of the
//! input, so it always rejects) or *semantic* (multiguard has the RFC 7578
//! reading, and the rule exists because some parsers read it differently).
//! A semantic rule only fires when one of the parsers it protects is in the
//! policy's targets. Which parsers a semantic rule protects is measured, not
//! guessed: `tests/soundness.rs` replays the recorded oracle runs once per
//! parser and fails if any parser ever reads an accepted body differently.

use core::fmt;

/// One of the recorded parser configurations (research/multiguard/oracles).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
#[repr(u8)]
pub enum Target {
    /// Go `mime/multipart` `Reader.NextPart` (streaming handlers, proxies).
    GoReader,
    /// Go `http.Request.ParseMultipartForm` (`FormValue`, `FormFile`).
    GoForm,
    /// Starlette `Request.form()` on python-multipart (FastAPI).
    Starlette,
    /// Werkzeug `parse_form_data` (Flask `request.form` / `request.files`).
    Werkzeug,
    /// Django `request.POST` / `request.FILES`.
    Django,
    /// busboy with default options (Express multer, Fastify).
    Busboy,
    /// formidable `IncomingForm.parse`.
    Formidable,
    /// Node's built-in fetch `Response.formData()` (undici).
    Undici,
    /// multer, the Rust crate behind axum's `Multipart`.
    Multer,
    /// Rack `Rack::Multipart.parse_multipart` (Rails, Sinatra).
    Rack,
    /// PHP `$_POST` / `$_FILES`.
    Php,
}

impl Target {
    /// Every target, in record column order.
    pub const ALL: [Target; 11] = [
        Target::GoReader,
        Target::GoForm,
        Target::Starlette,
        Target::Werkzeug,
        Target::Django,
        Target::Busboy,
        Target::Formidable,
        Target::Undici,
        Target::Multer,
        Target::Rack,
        Target::Php,
    ];

    /// The oracle name used in records and on the command line.
    pub const fn name(self) -> &'static str {
        match self {
            Target::GoReader => "go-reader",
            Target::GoForm => "go-form",
            Target::Starlette => "starlette",
            Target::Werkzeug => "werkzeug",
            Target::Django => "django",
            Target::Busboy => "busboy",
            Target::Formidable => "formidable",
            Target::Undici => "undici",
            Target::Multer => "multer",
            Target::Rack => "rack",
            Target::Php => "php",
        }
    }

    /// The pinned build the record was made with.
    pub const fn build(self) -> &'static str {
        match self {
            Target::GoReader | Target::GoForm => "Go 1.24.7 mime/multipart",
            Target::Starlette => "Starlette 1.10.0 + python-multipart 0.0.34",
            Target::Werkzeug => "Werkzeug 3.1.9",
            Target::Django => "Django 6.1.4",
            Target::Busboy => "busboy 1.6.0",
            Target::Formidable => "formidable 3.5.4",
            Target::Undici => "Node 22.23.5 fetch (undici 6.29.1)",
            Target::Multer => "multer 3.1.0 (Rust)",
            Target::Rack => "Rack 3.2.9",
            Target::Php => "PHP 8.3.6",
        }
    }

    /// Looks a target up by its oracle name.
    pub fn from_name(s: &str) -> Option<Target> {
        Target::ALL.iter().copied().find(|t| t.name() == s)
    }

    /// Whether the parser hands the application an ordered list of parts (as
    /// opposed to name -> values maps, where field / file order is lost).
    pub const fn ordered(self) -> bool {
        matches!(
            self,
            Target::GoReader | Target::Starlette | Target::Busboy | Target::Undici | Target::Multer
        )
    }
}

/// A set of [`Target`]s.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default)]
pub struct Targets(pub u16);

impl Targets {
    /// No parser.
    pub const NONE: Targets = Targets(0);
    /// Every recorded parser.
    pub const ALL: Targets = Targets((1 << 11) - 1);

    /// The set holding one target.
    pub const fn of(t: Target) -> Targets {
        Targets(1 << t as u8)
    }
    /// Set union.
    pub const fn with(self, t: Target) -> Targets {
        Targets(self.0 | 1 << t as u8)
    }
    /// Set union.
    pub const fn union(self, o: Targets) -> Targets {
        Targets(self.0 | o.0)
    }
    /// Whether `t` is in the set.
    pub const fn contains(self, t: Target) -> bool {
        self.0 & (1 << t as u8) != 0
    }
    /// Whether the sets share a target.
    pub const fn intersects(self, o: Targets) -> bool {
        self.0 & o.0 != 0
    }
    /// The targets in record column order.
    pub fn iter(self) -> impl Iterator<Item = Target> {
        Target::ALL.into_iter().filter(move |t| self.contains(*t))
    }
}

macro_rules! targets {
    () => { Targets::NONE };
    ($($t:ident),+ $(,)?) => { Targets(0 $(| 1 << Target::$t as u8)+) };
}

/// Why a body was rejected.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Rule {
    // C: the request Content-Type header
    C01NotFormData,
    C02BoundaryMissing,
    C03BoundarySyntax,
    C04ContentTypeParams,
    // B: framing
    B01Preamble,
    B02DelimiterSuffix,
    B03BareLineBreak,
    B04BoundaryInPart,
    B05Truncated,
    B06Epilogue,
    B07EmptyForm,
    B08BoundaryInData,
    // H: part headers
    H01HeaderSyntax,
    H02ObsFold,
    H03DuplicateHeader,
    H04TransferEncoding,
    H06HeaderControl,
    H07NoDisposition,
    // D: Content-Disposition
    D01DispositionType,
    D02ParamSyntax,
    D03DuplicateParam,
    D04ParamNameCase,
    D05ExtendedParam,
    D06UnknownParam,
    D07Backslash,
    D08UnquotedValue,
    D09NameMissing,
    D10DispositionLayout,
    // T: part Content-Type
    T01PartContentType,
    // N: field names
    N01NotUtf8,
    N02EmptyName,
    N03PhpRackSyntax,
    N04SurroundingSpace,
    N05Control,
    N06NonAscii,
    N07PercentEscape,
    N08DuplicateName,
    // F: filenames
    F01EmptyFilename,
    F02PathSeparator,
    F03DotName,
    F04HtmlEntity,
    F05Unprintable,
    F06NonAscii,
    F07PercentEscape,
    F08NotUtf8,
    F09FieldFileSplit,
    // V: field values
    V01ValueNotUtf8,
    V02ValueBom,
    // P: policy (only in `Policy::STRICT`)
    P01UnsafeFilename,
}

/// Static facts about a rule.
pub struct RuleInfo {
    pub code: &'static str,
    pub name: &'static str,
    /// `true`: multiguard has no reading of such input and always rejects.
    pub framing: bool,
    /// The parsers that read differently from multiguard when only this rule
    /// fires (semantic rules); empty for framing and policy rules.
    pub protects: Targets,
    /// One line on what the rule rejects.
    pub what: &'static str,
    /// The recorded parser split behind it.
    pub split: &'static str,
}

impl Rule {
    /// Every rule, in code order.
    pub const ALL: [Rule; 49] = [
        Rule::C01NotFormData,
        Rule::C02BoundaryMissing,
        Rule::C03BoundarySyntax,
        Rule::C04ContentTypeParams,
        Rule::B01Preamble,
        Rule::B02DelimiterSuffix,
        Rule::B03BareLineBreak,
        Rule::B04BoundaryInPart,
        Rule::B05Truncated,
        Rule::B06Epilogue,
        Rule::B07EmptyForm,
        Rule::B08BoundaryInData,
        Rule::H01HeaderSyntax,
        Rule::H02ObsFold,
        Rule::H03DuplicateHeader,
        Rule::H04TransferEncoding,
        Rule::H06HeaderControl,
        Rule::H07NoDisposition,
        Rule::D01DispositionType,
        Rule::D02ParamSyntax,
        Rule::D03DuplicateParam,
        Rule::D04ParamNameCase,
        Rule::D05ExtendedParam,
        Rule::D06UnknownParam,
        Rule::D07Backslash,
        Rule::D08UnquotedValue,
        Rule::D09NameMissing,
        Rule::D10DispositionLayout,
        Rule::T01PartContentType,
        Rule::N01NotUtf8,
        Rule::N02EmptyName,
        Rule::N03PhpRackSyntax,
        Rule::N04SurroundingSpace,
        Rule::N05Control,
        Rule::N06NonAscii,
        Rule::N07PercentEscape,
        Rule::N08DuplicateName,
        Rule::F01EmptyFilename,
        Rule::F02PathSeparator,
        Rule::F03DotName,
        Rule::F04HtmlEntity,
        Rule::F05Unprintable,
        Rule::F06NonAscii,
        Rule::F07PercentEscape,
        Rule::F08NotUtf8,
        Rule::F09FieldFileSplit,
        Rule::V01ValueNotUtf8,
        Rule::V02ValueBom,
        Rule::P01UnsafeFilename,
    ];

    /// The rule's static facts.
    pub const fn info(self) -> RuleInfo {
        use Rule::*;
        const fn f(
            code: &'static str,
            name: &'static str,
            what: &'static str,
            split: &'static str,
        ) -> RuleInfo {
            RuleInfo {
                code,
                name,
                framing: true,
                protects: Targets::NONE,
                what,
                split,
            }
        }
        const fn s(
            code: &'static str,
            name: &'static str,
            protects: Targets,
            what: &'static str,
            split: &'static str,
        ) -> RuleInfo {
            RuleInfo {
                code,
                name,
                framing: false,
                protects,
                what,
                split,
            }
        }
        match self {
            C01NotFormData => f(
                "C01",
                "not-form-data",
                "the media type is not exactly `multipart/form-data` (lowercase, no surrounding space)",
                "Werkzeug and Django ignore `MULTIPART/FORM-DATA`, Go and the rest parse it; Go's streaming reader and PHP also take multipart/mixed",
            ),
            C02BoundaryMissing => f(
                "C02",
                "boundary-missing",
                "no `boundary` parameter, or more than one",
                "with two boundary parameters, Starlette, Werkzeug and Django use the last, busboy, multer, undici and PHP the first, Go refuses",
            ),
            C03BoundarySyntax => f(
                "C03",
                "boundary-syntax",
                "the boundary is empty, longer than 70 bytes, or has a byte outside `0-9 A-Z a-z ' + - . _`",
                "space, `( ) , / : = ?` and quoting rules for them are read differently (busboy, multer, Rack and Werkzeug refuse `boundary= X`, Go and Django take it); Rack refuses boundaries over 70 bytes",
            ),
            C04ContentTypeParams => f(
                "C04",
                "content-type-params",
                "Content-Type parameters other than one `boundary` and an optional `charset=utf-8`, or whitespace / quoting outside `; boundary=B` and `; boundary=\"B\"`",
                "Starlette decodes field values in the Content-Type `charset`; the others ignore it",
            ),
            B01Preamble => f(
                "B01",
                "preamble",
                "bytes before the first boundary line",
                "Go, Werkzeug, Django, busboy, Rack, PHP skip a preamble, Starlette and undici refuse the body",
            ),
            B02DelimiterSuffix => f(
                "B02",
                "delimiter-suffix",
                "a boundary line with bytes after the boundary (transport padding, or a longer string that starts with the boundary)",
                "`--B ` is a boundary for Go, Werkzeug, Django and multer, junk for busboy and PHP (the part vanishes), an error for Starlette, undici, formidable and Rack; `CRLF--Bx` inside data ends the part for Django, PHP and busboy only",
            ),
            B03BareLineBreak => f(
                "B03",
                "bare-line-break",
                "a line break other than CRLF in a boundary line or a part header",
                "Go, Werkzeug and PHP accept bare LF, Django drops the part, everyone else refuses",
            ),
            B04BoundaryInPart => f(
                "B04",
                "boundary-in-part",
                "`--` + boundary inside a part's headers or data",
                "Django ends a part at `--B` anywhere, not only after CRLF; a value `x--B` is cut to `x` there and the bytes after it can become more parts",
            ),
            B05Truncated => f(
                "B05",
                "truncated",
                "no closing boundary, or a part without the blank line that ends its headers",
                "Django and PHP keep the parts so far, Starlette returns an empty form, the others refuse",
            ),
            B06Epilogue => f(
                "B06",
                "epilogue",
                "anything after the closing boundary but one CRLF",
                "Django and PHP keep parsing after `--B--`: parts placed there exist only for them; undici refuses any epilogue",
            ),
            B07EmptyForm => s(
                "B07",
                "empty-form",
                targets!(Rack),
                "a body with no parts",
                "Rack refuses `--B--` without a CRLF after it",
            ),
            B08BoundaryInData => s(
                "B08",
                "boundary-in-data",
                targets!(Undici),
                "the boundary string (without the leading dashes) inside a part's data",
                "undici ends a part at the first occurrence of the bare boundary and then refuses the body",
            ),
            H01HeaderSyntax => f(
                "H01",
                "header-syntax",
                "a part header line without `:`, with an empty or non-token name, or with space before the colon",
                "`Content-Disposition :` is the disposition for Werkzeug, Django and undici, unknown for Go and PHP, an error for the rest",
            ),
            H02ObsFold => f(
                "H02",
                "obs-fold",
                "a folded (continued) part header line",
                "Go, Werkzeug, busboy, Rack and PHP unfold, Django drops the part, Starlette, formidable, undici and multer refuse",
            ),
            H03DuplicateHeader => f(
                "H03",
                "duplicate-header",
                "Content-Disposition or Content-Type twice in one part",
                "Go, busboy, Werkzeug, Rack and PHP use the first Content-Disposition, Starlette, undici, multer, Django and formidable the last: one field, two names",
            ),
            H04TransferEncoding => f(
                "H04",
                "transfer-encoding",
                "a Content-Transfer-Encoding part header",
                "Django and undici base64-decode the value, Go decodes quoted-printable, formidable refuses quoted-printable, the rest keep the bytes",
            ),
            H06HeaderControl => f(
                "H06",
                "header-control",
                "a control byte (or DEL) in a part header",
                "Go, busboy and multer refuse NUL in a header, PHP truncates the value at it, the others keep it",
            ),
            H07NoDisposition => f(
                "H07",
                "no-disposition",
                "a part without Content-Disposition",
                "Go and multer give it an empty name, formidable `null`, Rack `text/plain[]`, Starlette, Werkzeug and undici refuse the body, Django, busboy and PHP drop the part",
            ),
            D01DispositionType => f(
                "D01",
                "disposition-type",
                "the disposition type is not `form-data`",
                "Go and busboy drop an `attachment` part (no form name), Starlette, multer, Werkzeug, Django, Rack and PHP keep it, undici refuses",
            ),
            D02ParamSyntax => f(
                "D02",
                "param-syntax",
                "Content-Disposition parameters not in the form `; name=\"value\"`",
                "-",
            ),
            D03DuplicateParam => f(
                "D03",
                "duplicate-param",
                "a Content-Disposition parameter given twice",
                "`name=\"f\"; name=\"g\"`: busboy, formidable and multer bind f, Starlette, Werkzeug, Django, Rack and PHP bind g, Go drops the part",
            ),
            D04ParamNameCase => s(
                "D04",
                "param-name-case",
                targets!(Multer, Rack),
                "a parameter name not spelled `name` / `filename`",
                "-",
            ),
            D05ExtendedParam => f(
                "D05",
                "extended-param",
                "an RFC 5987 / 2231 parameter (`filename*=`, `name*=`)",
                "`filename*` wins for Go, Werkzeug, Django, busboy and Rack, Starlette, multer and PHP use `filename`, undici refuses",
            ),
            D06UnknownParam => s(
                "D06",
                "unknown-param",
                targets!(Formidable),
                "a Content-Disposition parameter other than `name` and `filename`",
                "-",
            ),
            D07Backslash => f(
                "D07",
                "backslash",
                "a backslash in a quoted parameter value",
                "Go, Starlette, Werkzeug, Django, PHP read `\\\\` as one backslash and `\\\"` as a quote, undici and multer keep both bytes",
            ),
            D08UnquotedValue => s(
                "D08",
                "unquoted-value",
                targets!(Undici, Php),
                "an unquoted parameter value (`name=f`)",
                "undici refuses unquoted values, the others read the token",
            ),
            D09NameMissing => f(
                "D09",
                "name-missing",
                "no `name` parameter",
                "Go's form and PHP drop the part, Starlette and Werkzeug refuse the body, Rack invents `text/plain[]`",
            ),
            D10DispositionLayout => s(
                "D10",
                "disposition-layout",
                targets!(Undici, Formidable),
                "Content-Disposition not exactly `form-data; name=\"N\"` with an optional `; filename=\"F\"`",
                "undici's parser only matches that byte layout and refuses everything else",
            ),
            T01PartContentType => s(
                "T01",
                "part-content-type",
                targets!(Busboy, Multer, Formidable),
                "a part Content-Type that is not `type/subtype` with optional parameters",
                "-",
            ),
            N01NotUtf8 => f(
                "N01",
                "name-not-utf8",
                "a field name that is not UTF-8",
                "Starlette falls back to Latin-1, the Python parsers replace bytes, Go and PHP keep them",
            ),
            N02EmptyName => s(
                "N02",
                "empty-name",
                targets!(GoForm, Django, Busboy, Rack, Php),
                "an empty field name (`name=\"\"`)",
                "Go's form and PHP drop the part, busboy reports no name, Rack invents `text/plain[]`",
            ),
            N03PhpRackSyntax => s(
                "N03",
                "php-rack-name",
                targets!(Php, Rack),
                "a field name with `[`, `]`, `.` or space",
                "PHP and Rack turn `a[]` / `a[b]` into arrays, PHP turns `a.b` and `a b` into `a_b`",
            ),
            N04SurroundingSpace => s(
                "N04",
                "name-space",
                targets!(Django, Php),
                "a field name with leading or trailing whitespace",
                "Django strips it, PHP drops leading spaces",
            ),
            N05Control => s(
                "N05",
                "name-control",
                targets!(Php),
                "a control byte in a field name",
                "-",
            ),
            N06NonAscii => s(
                "N06",
                "name-non-ascii",
                targets!(Busboy),
                "a non-ASCII field name",
                "busboy decodes parameters as Latin-1 by default",
            ),
            N07PercentEscape => s(
                "N07",
                "name-percent",
                targets!(Werkzeug, Undici),
                "`%22`, `%0A` or `%0D` in a field name",
                "WHATWG escapes; Werkzeug, Rack and undici decode them",
            ),
            N08DuplicateName => s(
                "N08",
                "duplicate-name",
                targets!(Php, Rack, Formidable),
                "two parts with the same name",
                "PHP and Rack keep only the last value; Go's FormValue, Werkzeug's form[k] return the first, Starlette's and Django's the last",
            ),
            F01EmptyFilename => s(
                "F01",
                "empty-filename",
                targets!(GoForm, Django, Busboy, Rack, Php),
                "`filename=\"\"` (an unfilled file input)",
                "Go's form and Django make it a field, PHP an upload error, Rack drops it, busboy reports no filename, the rest an empty file",
            ),
            F02PathSeparator => s(
                "F02",
                "path-separator",
                targets!(GoReader, GoForm, Django, Busboy, Rack, Php),
                "a `/` or `\\` in a filename (path traversal)",
                "Go, Django, busboy, Rack and PHP keep only the last component, Starlette, Werkzeug, undici and multer pass `../../etc/passwd` to the application",
            ),
            F03DotName => s(
                "F03",
                "dot-filename",
                targets!(Django, Busboy),
                "a filename that is `.` or `..`",
                "Django drops the file, busboy empties the name",
            ),
            F04HtmlEntity => s(
                "F04",
                "html-entity",
                targets!(Django),
                "an HTML character reference (`&amp;`, `&#47;`) in a filename",
                "Django unescapes filenames: `..&#47;x` is `../x` there",
            ),
            F05Unprintable => s(
                "F05",
                "filename-unprintable",
                targets!(Django),
                "a control or non-printable character in a filename",
                "Django deletes non-printable characters, PHP cuts at NUL",
            ),
            F06NonAscii => s(
                "F06",
                "filename-non-ascii",
                targets!(Busboy),
                "a non-ASCII filename",
                "busboy decodes parameters as Latin-1 by default",
            ),
            F07PercentEscape => s(
                "F07",
                "filename-percent",
                targets!(Werkzeug, Formidable, Undici, Rack),
                "`%22`, `%0A` or `%0D` in a filename",
                "WHATWG escapes; Werkzeug, Rack and undici decode them",
            ),
            F08NotUtf8 => f(
                "F08",
                "filename-not-utf8",
                "a filename that is not UTF-8",
                "decoders disagree byte by byte",
            ),
            F09FieldFileSplit => s(
                "F09",
                "field-file-split",
                targets!(Formidable, Busboy, Rack),
                "a file part without Content-Type, or a field part with one",
                "formidable decides file or field by Content-Type, not by filename; busboy and Rack decode a field in its charset",
            ),
            V01ValueNotUtf8 => s(
                "V01",
                "value-not-utf8",
                targets!(Starlette, Werkzeug, Django, Busboy, Formidable, Undici),
                "a field value (no filename) that is not UTF-8",
                "Starlette falls back to Latin-1, Werkzeug, Django, busboy, formidable and undici replace bytes",
            ),
            V02ValueBom => s(
                "V02",
                "value-bom",
                targets!(Undici),
                "a field value that starts with a UTF-8 byte order mark",
                "undici strips it, the others keep it",
            ),
            P01UnsafeFilename => RuleInfo {
                code: "P01",
                name: "unsafe-filename",
                framing: false,
                protects: Targets::NONE,
                what: "a filename that is unsafe to use as a path on any common file system (see `filename::check`)",
                split: "policy",
            },
        }
    }

    /// `C01`, `B04`, ...
    pub const fn code(self) -> &'static str {
        self.info().code
    }
    /// `not-form-data`, `boundary-in-part`, ...
    pub const fn name(self) -> &'static str {
        self.info().name
    }
    /// Looks a rule up by code or name.
    pub fn from_str(s: &str) -> Option<Rule> {
        Rule::ALL
            .iter()
            .copied()
            .find(|r| r.code().eq_ignore_ascii_case(s) || r.name() == s)
    }
}

impl fmt::Display for Rule {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} {}", self.code(), self.name())
    }
}
