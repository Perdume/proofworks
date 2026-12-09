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
        matches!(self, Target::GoReader | Target::Starlette | Target::Busboy | Target::Undici | Target::Multer)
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
    C05BoundaryKeyword,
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
    H05HeaderControl,
    H06NoDisposition,
    // D: Content-Disposition
    D01DispositionType,
    D02ParamSyntax,
    D03DuplicateParam,
    D04ParamNameCase,
    D05ExtendedParam,
    D06Backslash,
    D07UnquotedValue,
    D08NameMissing,
    D09DispositionLayout,
    // T: part Content-Type
    T01PartContentType,
    // N: field names
    N01NotUtf8,
    N02EmptyName,
    N03PhpRackSyntax,
    N04SurroundingSpace,
    N05NonAscii,
    N06PercentEscape,
    N07DuplicateName,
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
    pub const ALL: [Rule; 48] = [
        Rule::C01NotFormData,
        Rule::C02BoundaryMissing,
        Rule::C03BoundarySyntax,
        Rule::C04ContentTypeParams,
        Rule::C05BoundaryKeyword,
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
        Rule::H05HeaderControl,
        Rule::H06NoDisposition,
        Rule::D01DispositionType,
        Rule::D02ParamSyntax,
        Rule::D03DuplicateParam,
        Rule::D04ParamNameCase,
        Rule::D05ExtendedParam,
        Rule::D06Backslash,
        Rule::D07UnquotedValue,
        Rule::D08NameMissing,
        Rule::D09DispositionLayout,
        Rule::T01PartContentType,
        Rule::N01NotUtf8,
        Rule::N02EmptyName,
        Rule::N03PhpRackSyntax,
        Rule::N04SurroundingSpace,
        Rule::N05NonAscii,
        Rule::N06PercentEscape,
        Rule::N07DuplicateName,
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
        const fn f(code: &'static str, name: &'static str, what: &'static str, split: &'static str) -> RuleInfo {
            RuleInfo { code, name, framing: true, protects: Targets::NONE, what, split }
        }
        const fn s(code: &'static str, name: &'static str, protects: Targets, what: &'static str, split: &'static str) -> RuleInfo {
            RuleInfo { code, name, framing: false, protects, what, split }
        }
        match self {
            C01NotFormData => f(
                "C01",
                "not-form-data",
                "the media type is not exactly `multipart/form-data`",
                "`multipart/mixed`: Go's reader and formidable parse it as a form, PHP sees nothing, the rest refuse; `MULTIPART/FORM-DATA`: Werkzeug and Django ignore it, the rest parse it",
            ),
            C02BoundaryMissing => f(
                "C02",
                "boundary-missing",
                "no `boundary` parameter, or more than one",
                "`boundary=X; boundary=Y`: busboy, formidable, undici, multer and PHP use X, Django uses Y (and reads the X delimiters as data), Werkzeug sees no parts, Go, Starlette and Rack refuse",
            ),
            C03BoundarySyntax => f(
                "C03",
                "boundary-syntax",
                "a boundary that is empty, longer than 70 bytes, all dashes, or has a byte outside `0-9 A-Z a-z ' + - . _`",
                "`boundary= X`: Go, Starlette and Django use X, Werkzeug and PHP see no parts, busboy, formidable, undici, multer and Rack refuse; undici finds the delimiter of an all-dash boundary in the wrong place",
            ),
            C04ContentTypeParams => f(
                "C04",
                "content-type-params",
                "Content-Type parameters other than one `boundary` and an optional `charset=utf-8`, or spacing other than `; `",
                "`boundary=\"X` (no closing quote): undici reads the form, Django reads it with the delimiters inside the value, Werkzeug and PHP see nothing, the rest refuse; Starlette decodes fields in the `charset` given",
            ),
            C05BoundaryKeyword => s(
                "C05",
                "boundary-keyword",
                targets!(Formidable),
                "a boundary containing `json`, `octet-stream` or `urlencoded`, in any case",
                "formidable picks its parser by searching the whole Content-Type value: with boundary `octet-stream` the form becomes one file holding the raw body, a boundary containing `json` makes it refuse (about 1 in 80,000 Chromium boundaries does)",
            ),
            B01Preamble => f(
                "B01",
                "preamble",
                "bytes before the first boundary line",
                "` --X`: Werkzeug, Django and multer skip the space and read the parts, Go, busboy, formidable and PHP find none, Starlette, undici and Rack refuse",
            ),
            B02DelimiterSuffix => f(
                "B02",
                "delimiter-suffix",
                "a boundary line with bytes after the boundary (transport padding, or a longer string that starts with the boundary)",
                "`--X ` before a second part: Go, Starlette, Werkzeug, Django and multer read two parts, busboy and PHP drop the second, formidable and Rack fold it into the first part's value, undici refuses",
            ),
            B03BareLineBreak => f(
                "B03",
                "bare-line-break",
                "a line break other than CRLF in a boundary line or part header",
                "`--X\\n`: Werkzeug and PHP read the part, Django and busboy see no parts, the rest refuse",
            ),
            B04BoundaryInPart => f(
                "B04",
                "boundary-in-part",
                "`--` + boundary inside a part's headers or data",
                "Django ends a part at `--X` even without CRLF before it: `v--X--` is `v` there, PHP keeps `v--X--`, Starlette and Werkzeug see no parts, the rest refuse; bytes after the cut become more parts for Django",
            ),
            B05Truncated => f(
                "B05",
                "truncated",
                "no closing boundary, or a part without the blank line that ends its headers",
                "a body that ends after `--X\\r\\n`: Go, Starlette, Django, formidable and PHP keep the parts so far, Werkzeug sees none, busboy, undici, multer and Rack refuse",
            ),
            B06Epilogue => f(
                "B06",
                "epilogue",
                "anything after the closing boundary but one CRLF",
                "Django and PHP keep parsing after `--X--`: a part placed there exists only for them; undici refuses any epilogue",
            ),
            B07EmptyForm => {
                s("B07", "empty-form", targets!(Rack), "a body with no parts", "Rack refuses `--X--` without a CRLF after it; the rest see an empty form")
            }
            B08BoundaryInData => s(
                "B08",
                "boundary-in-data",
                targets!(Undici),
                "the boundary string (without the leading dashes) inside a part's data",
                "undici looks for the bare boundary, not CRLF `--` boundary, and refuses the body when the data contains it (boundary `0`, value `v0`)",
            ),
            H01HeaderSyntax => f(
                "H01",
                "header-syntax",
                "a part header line without `:`, with an empty or non-token name, or with space before the colon",
                "`Content-Disposition :`: Werkzeug, Django and undici read the field, Go's reader a nameless part, Go's form and PHP nothing, Rack a field named `text/plain[]`, Starlette, busboy, formidable and multer refuse",
            ),
            H02ObsFold => f(
                "H02",
                "obs-fold",
                "a folded (continued) part header line",
                "Go, Werkzeug, busboy, Rack and PHP unfold it, Django drops a part whose Content-Disposition is folded, Starlette, formidable, undici and multer refuse",
            ),
            H03DuplicateHeader => f(
                "H03",
                "duplicate-header",
                "Content-Disposition or Content-Type twice in one part",
                "`name=\"g\"` then `name=\"f\"`: Go, Werkzeug, busboy and PHP bind g, Starlette, Django, formidable, undici and multer bind f, Rack drops the part; with two Content-Types, Go, Starlette, busboy, Werkzeug, Rack and PHP use the first",
            ),
            H04TransferEncoding => f(
                "H04",
                "transfer-encoding",
                "a Content-Transfer-Encoding part header",
                "`base64`: Django and undici decode the value, formidable keeps its first four base64 characters, the rest keep the bytes; `quoted-printable`: Go decodes, formidable refuses",
            ),
            H05HeaderControl => f(
                "H05",
                "header-control",
                "a control byte (or DEL) in a part header",
                "NUL in a name: Go, busboy and multer refuse, PHP cuts the name at the NUL, the rest keep it",
            ),
            H06NoDisposition => f(
                "H06",
                "no-disposition",
                "a part without Content-Disposition",
                "Go's reader and multer return a nameless part, formidable one named `null`, Rack one named `text/plain[]`, Go's form, Werkzeug, Django, busboy and PHP drop it, Starlette and undici refuse",
            ),
            D01DispositionType => f(
                "D01",
                "disposition-type",
                "a disposition type other than `form-data`",
                "no type (`name=\"f\"` alone): formidable, multer and PHP read field f, Go's reader a nameless part, Go's form, Django and busboy drop it, Starlette and undici refuse, Werkzeug and Rack crash; `attachment`: Go and busboy drop the part",
            ),
            D02ParamSyntax => f(
                "D02",
                "param-syntax",
                "Content-Disposition parameters not of the form `; name=value` (unterminated quotes, space around `=`, a stray `;`)",
                "`name=\"f` (no closing quote): Starlette and Django read `\"f`, PHP `f`, formidable `null`, Rack `text/plain[]`, Go's reader and multer no name, Go's form and busboy drop it, Werkzeug crashes, undici refuses",
            ),
            D03DuplicateParam => f(
                "D03",
                "duplicate-param",
                "a Content-Disposition parameter given twice",
                "`name=\"f\"; name=\"g\"`: Starlette, Werkzeug, Django, Rack and PHP bind g, busboy, formidable and multer bind f, Go's reader gives no name, Go's form drops the part, undici refuses",
            ),
            D04ParamNameCase => s(
                "D04",
                "param-name-case",
                targets!(Multer, Rack),
                "a parameter name not spelled `name` / `filename`",
                "`NAME=\"f\"`: multer finds no name, Rack invents `text/plain[]`, the rest read f",
            ),
            D05ExtendedParam => f(
                "D05",
                "extended-param",
                "an RFC 5987 / 2231 parameter (`filename*=`, `name*=`)",
                "`filename=\"a.txt\"; filename*=UTF-8''b.txt`: Go, Werkzeug, Django, busboy and Rack use b.txt, Starlette, multer and PHP a.txt; `name*` alone: Go, Werkzeug and Django read the name, the rest do not",
            ),
            D06Backslash => f(
                "D06",
                "backslash",
                "a backslash in a quoted parameter value",
                "`a\\b`: Werkzeug and Rack drop the backslash, the rest keep it; `a\\\"b`: Go, Starlette, Werkzeug, Django and PHP read a quote, undici and multer keep the backslash",
            ),
            D07UnquotedValue => s(
                "D07",
                "unquoted-value",
                targets!(Php),
                "an unquoted parameter value (`name=f`, `name='f'`)",
                "PHP strips single quotes (`'f'` is f), the others keep them",
            ),
            D08NameMissing => f(
                "D08",
                "name-missing",
                "no `name` parameter",
                "`form-data` alone: Go's form, Django and PHP drop the part, Go's reader, busboy and multer give no name, formidable `null`, Starlette and undici refuse, Werkzeug and Rack crash",
            ),
            D09DispositionLayout => s(
                "D09",
                "disposition-layout",
                targets!(Undici, Formidable),
                "Content-Disposition not exactly `form-data; name=\"N\"` with an optional `; filename=\"F\"`",
                "undici's parser matches only that byte layout and refuses anything else; formidable misses the filename when whitespace follows it, so the file becomes a field",
            ),
            T01PartContentType => s(
                "T01",
                "part-content-type",
                targets!(Busboy, Multer, Formidable),
                "a part Content-Type that is not `type/subtype` with optional parameters",
                "an empty Content-Type: formidable makes the file a field; busboy and multer normalize odd values (`image/png, text/html`) differently",
            ),
            N01NotUtf8 => f(
                "N01",
                "name-not-utf8",
                "a field name that is not UTF-8",
                "`\\xe9`: Go, Rack and PHP keep the byte, Starlette and busboy read é, formidable and undici U+FFFD, multer no name, Werkzeug and Django drop the part",
            ),
            N02EmptyName => s(
                "N02",
                "empty-name",
                targets!(GoForm, Django, Busboy, Rack, Php),
                "an empty field name (`name=\"\"`)",
                "Go's form and PHP drop the part, Django drops an empty-named file, busboy reports no name, Rack invents `text/plain[]`",
            ),
            N03PhpRackSyntax => s(
                "N03",
                "php-rack-name",
                targets!(Php, Rack),
                "a field name with `[`, `]`, `.` or space",
                "PHP and Rack turn `a[]` / `a[b]` into arrays, PHP turns `a.b` and `a b` into `a_b` and drops leading spaces",
            ),
            N04SurroundingSpace => {
                s("N04", "name-space", targets!(Django), "a field name with leading or trailing whitespace", "Django strips it (`a\\t` is `a`)")
            }
            N05NonAscii => {
                s("N05", "name-non-ascii", targets!(Busboy), "a non-ASCII field name", "busboy decodes parameters as Latin-1 by default: `é` becomes `Ã©`")
            }
            N06PercentEscape => s(
                "N06",
                "name-percent",
                targets!(Werkzeug, Undici),
                "`%XX` in a field name",
                "Werkzeug and undici decode the WHATWG escapes `%22`, `%0A`, `%0D`; the rest keep them",
            ),
            N07DuplicateName => s(
                "N07",
                "duplicate-name",
                targets!(Php, Rack, Formidable),
                "two parts with the same name",
                "PHP and Rack keep only the last value, formidable lists same-name files in the order they finish writing; Go's FormValue and Werkzeug's form[k] return the first, Starlette and Django the last",
            ),
            F01EmptyFilename => s(
                "F01",
                "empty-filename",
                targets!(GoForm, Django, Busboy, Rack, Php),
                "`filename=\"\"` (an unfilled file input)",
                "Go's reader, Starlette, Werkzeug, undici and multer give a file with an empty name, Go's form, Django and busboy a field, Rack drops it, PHP reports upload error 4",
            ),
            F02PathSeparator => s(
                "F02",
                "path-separator",
                targets!(GoReader, GoForm, Django, Busboy, Rack, Php),
                "a `/` or `\\` in a filename (path traversal)",
                "`../../etc/passwd`: Go, Django, busboy, Rack and PHP keep `passwd`, Starlette, Werkzeug, formidable, undici and multer hand the whole path to the application",
            ),
            F03DotName => {
                s("F03", "dot-filename", targets!(Django, Busboy), "a filename that is `.` or `..`", "Django drops the file, busboy empties the name")
            }
            F04HtmlEntity => s(
                "F04",
                "html-entity",
                targets!(Django),
                "an HTML character reference (`&amp;`, `&#47;`) in a filename",
                "Django unescapes filenames (`&amp` is `&`, `..&#47;x` is `../x` before its own basename step)",
            ),
            F05Unprintable => s(
                "F05",
                "filename-unprintable",
                targets!(Django),
                "a control or non-printable character in a filename",
                "Django deletes non-printable characters (`a\\t.txt` is `a.txt`)",
            ),
            F06NonAscii => s(
                "F06",
                "filename-non-ascii",
                targets!(Busboy),
                "a non-ASCII filename",
                "busboy decodes parameters as Latin-1 by default: `사진.png` arrives as mojibake",
            ),
            F07PercentEscape => s(
                "F07",
                "filename-percent",
                targets!(Werkzeug, Formidable, Undici, Rack),
                "`%XX` in a filename",
                "Werkzeug, formidable, undici and Rack decode the WHATWG escape `%22` (browsers send `a\"b.txt` as `a%22b.txt`), the rest keep it",
            ),
            F08NotUtf8 => f(
                "F08",
                "filename-not-utf8",
                "a filename that is not UTF-8",
                "`\\xe9.txt`: Go, Rack and PHP keep the byte, Starlette and busboy read é, formidable and undici U+FFFD, multer loses the filename, Werkzeug and Django drop the part",
            ),
            F09FieldFileSplit => s(
                "F09",
                "field-file-split",
                targets!(Busboy, Formidable, Rack),
                "a file part without Content-Type, or a field part with one",
                "formidable decides file or field by Content-Type, not by filename; busboy decodes a field in the charset of its Content-Type; Rack crashes on a field with an empty Content-Type",
            ),
            V01ValueNotUtf8 => s(
                "V01",
                "value-not-utf8",
                targets!(Starlette, Werkzeug, Django, Busboy, Formidable, Undici),
                "a field value (no filename) that is not UTF-8",
                "Starlette falls back to Latin-1, Werkzeug, Django, busboy, formidable and undici substitute U+FFFD, Go, multer, Rack and PHP keep the bytes",
            ),
            V02ValueBom => {
                s("V02", "value-bom", targets!(Undici), "a field value that starts with a UTF-8 byte order mark", "undici strips it, the others keep it")
            }
            P01UnsafeFilename => RuleInfo {
                code: "P01",
                name: "unsafe-filename",
                framing: false,
                protects: Targets::NONE,
                what: "a filename that is not safe as one path component on Linux, macOS and Windows (see `filename::check`)",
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
    pub fn lookup(s: &str) -> Option<Rule> {
        Rule::ALL.iter().copied().find(|r| r.code().eq_ignore_ascii_case(s) || r.name() == s)
    }
}

impl fmt::Display for Rule {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} {}", self.code(), self.name())
    }
}
