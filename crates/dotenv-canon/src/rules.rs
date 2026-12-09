//! Why a file is rejected. Every rule names a construct on which the six modelled loaders
//! split; `example()` is a minimal file that shows the split (tests run every example through
//! the models and require that they disagree), and `dotenv-canon explain RULE` prints it.

/// A rejection rule.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Rule {
    Bom,
    ControlCharacter,
    LineSeparator,
    Indented,
    TrailingWhitespace,
    NoEquals,
    BadKey,
    ExportEmpty,
    ExportAmbiguous,
    DuplicateKey,
    ReservedKey,
    UnquotedWhitespace,
    UnquotedHash,
    Dollar,
    Backslash,
    UnquotedQuote,
    AfterQuote,
    UnterminatedQuote,
    SingleQuoteInterpolation,
    CommentAfterEmpty,
    CommentSpacing,
    CommentHash,
}

impl Rule {
    pub const ALL: [Rule; 22] = [
        Rule::Bom,
        Rule::ControlCharacter,
        Rule::LineSeparator,
        Rule::Indented,
        Rule::TrailingWhitespace,
        Rule::NoEquals,
        Rule::BadKey,
        Rule::ExportEmpty,
        Rule::ExportAmbiguous,
        Rule::DuplicateKey,
        Rule::ReservedKey,
        Rule::UnquotedWhitespace,
        Rule::UnquotedHash,
        Rule::Dollar,
        Rule::Backslash,
        Rule::UnquotedQuote,
        Rule::AfterQuote,
        Rule::UnterminatedQuote,
        Rule::SingleQuoteInterpolation,
        Rule::CommentAfterEmpty,
        Rule::CommentSpacing,
        Rule::CommentHash,
    ];

    /// Stable code: F = file, L = line structure, V = value, C = comment.
    pub fn code(self) -> &'static str {
        match self {
            Rule::Bom => "F01",
            Rule::ControlCharacter => "F02",
            Rule::LineSeparator => "F03",
            Rule::Indented => "L01",
            Rule::TrailingWhitespace => "L02",
            Rule::NoEquals => "L03",
            Rule::BadKey => "L04",
            Rule::ExportEmpty => "L05",
            Rule::ExportAmbiguous => "L06",
            Rule::DuplicateKey => "L07",
            Rule::ReservedKey => "L08",
            Rule::UnquotedWhitespace => "V01",
            Rule::UnquotedHash => "V02",
            Rule::Dollar => "V03",
            Rule::Backslash => "V04",
            Rule::UnquotedQuote => "V05",
            Rule::AfterQuote => "V06",
            Rule::UnterminatedQuote => "V07",
            Rule::SingleQuoteInterpolation => "V08",
            Rule::CommentAfterEmpty => "V09",
            Rule::CommentSpacing => "C01",
            Rule::CommentHash => "C02",
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Rule::Bom => "bom",
            Rule::ControlCharacter => "control-character",
            Rule::LineSeparator => "line-separator",
            Rule::Indented => "indented",
            Rule::TrailingWhitespace => "trailing-whitespace",
            Rule::NoEquals => "no-equals",
            Rule::BadKey => "bad-key",
            Rule::ExportEmpty => "export-empty",
            Rule::ExportAmbiguous => "export-ambiguous",
            Rule::DuplicateKey => "duplicate-key",
            Rule::ReservedKey => "reserved-key",
            Rule::UnquotedWhitespace => "unquoted-whitespace",
            Rule::UnquotedHash => "unquoted-hash",
            Rule::Dollar => "dollar",
            Rule::Backslash => "backslash",
            Rule::UnquotedQuote => "unquoted-quote",
            Rule::AfterQuote => "after-quote",
            Rule::UnterminatedQuote => "unterminated-quote",
            Rule::SingleQuoteInterpolation => "single-quote-interpolation",
            Rule::CommentAfterEmpty => "comment-after-empty",
            Rule::CommentSpacing => "comment-spacing",
            Rule::CommentHash => "comment-hash",
        }
    }

    /// One sentence: what is rejected and how the loaders split on it.
    pub fn summary(self) -> &'static str {
        match self {
            Rule::Bom => {
                "The file starts with a byte-order mark: Node keeps it in the first key and godotenv fails, the others drop it."
            }
            Rule::ControlCharacter => {
                "A control character other than tab and the line break (LF or CR LF): loaders disagree on whether it is whitespace, part of the value or a line break; Compose and dotenvy even keep the CR of a CR LF inside quotes that the others drop."
            }
            Rule::LineSeparator => {
                "U+2028 or U+2029 outside quotes: npm dotenv treats them as line breaks, the others as text."
            }
            Rule::Indented => {
                "A line starts with whitespace: Node 22 and 24 read an indented comment that follows a quoted value as a variable."
            }
            Rule::TrailingWhitespace => {
                "A line ends with a space: dotenvy fails on it at the end of the file, and Node reads `KEY= ` followed by a line break as taking the next line as its value."
            }
            Rule::NoEquals => {
                "A line without `=` (a bare key, or `KEY: value`): python-dotenv reads a bare key as unset and drops an earlier value, npm dotenv and Node skip it, Compose looks it up in the environment, godotenv and dotenvy fail."
            }
            Rule::BadKey => {
                "A key that is not [A-Za-z_][A-Za-z0-9_.]*: godotenv and dotenvy reject `-`, dotenvy rejects a leading digit, and non-ASCII keys are accepted or rejected byte by byte by godotenv."
            }
            Rule::ExportEmpty => {
                "`export KEY=` with an empty value: Node 22 and 24 set a variable literally named `export KEY`."
            }
            Rule::ExportAmbiguous => {
                "`export` followed by a space and `=`: python-dotenv skips the line, godotenv sets a variable with an empty name, Compose fails, the others set a variable named `export`."
            }
            Rule::DuplicateKey => "A key defined twice: dotenvy keeps the first value, the others keep the last.",
            Rule::ReservedKey => {
                "The key `__proto__`: npm dotenv assigns it to a plain object, which sets the object's prototype instead of a variable, so the variable is lost."
            }
            Rule::UnquotedWhitespace => {
                "Whitespace inside or around an unquoted value: dotenvy fails at a space, and the loaders trim different sets of whitespace characters."
            }
            Rule::UnquotedHash => {
                "`#` inside an unquoted value: npm dotenv and Node end the value there, the others keep it (or need a space before it to start a comment)."
            }
            Rule::Dollar => {
                "`$` in an unquoted or double-quoted value: npm dotenv and Node never expand, the other four expand different syntaxes (python-dotenv only `${NAME}`, godotenv only upper-case names, dotenvy drops a lone `$`, Compose fails on `${1}`)."
            }
            Rule::Backslash => {
                "A backslash outside single quotes (other than `\\n` in double quotes), or before `\\`, `'` or the closing quote inside single quotes: each loader has its own escape set."
            }
            Rule::UnquotedQuote => {
                "A quote character inside an unquoted value, or a backtick at its start: dotenvy reads quotes shell-style, npm dotenv and Node strip backticks."
            }
            Rule::AfterQuote => {
                "Text after a closing quote: the six loaders produce up to five different results (ignored, concatenated, kept with the quotes, a new statement, an error)."
            }
            Rule::UnterminatedQuote => {
                "A quote that is never closed: some loaders fail, some take the rest of the line, some take the rest of the file."
            }
            Rule::SingleQuoteInterpolation => {
                "`${NAME}` inside single quotes: python-dotenv expands it, the other five keep it literally."
            }
            Rule::CommentAfterEmpty => {
                "`KEY= # comment`: godotenv and Compose read `# comment` as the value, the others an empty value."
            }
            Rule::CommentSpacing => {
                "An inline comment not introduced by exactly one space before `#`: Compose keeps a tab-separated comment in the value, and dotenvy fails on a quote character in a comment that follows two spaces."
            }
            Rule::CommentHash => {
                "`#` after a space, tab or no-break space inside an inline comment: godotenv ends an unquoted value at the last such `#` of the line, the others at the first."
            }
        }
    }

    /// A minimal file on which the loaders split because of this rule.
    pub fn example(self) -> &'static str {
        match self {
            Rule::Bom => "\u{feff}A=1\n",
            Rule::ControlCharacter => "A='x\r\ny'\r\n",
            Rule::LineSeparator => "A=1 #\u{2028}B=2\n",
            Rule::Indented => "A='x'\n  #B=1\n",
            Rule::TrailingWhitespace => "A= \nB=2\n",
            Rule::NoEquals => "A=1\nA\n",
            Rule::BadKey => "A-B=1\n",
            Rule::ExportEmpty => "export A=\n",
            Rule::ExportAmbiguous => "export =1\n",
            Rule::DuplicateKey => "A=1\nA=2\n",
            Rule::ReservedKey => "__proto__=x\n",
            Rule::UnquotedWhitespace => "A=a b\n",
            Rule::UnquotedHash => "A=a#b\n",
            Rule::Dollar => "B=x\nA=${B}y\n",
            Rule::Backslash => "A=\"a\\\"b\"\n",
            Rule::UnquotedQuote => "A=`x`\n",
            Rule::AfterQuote => "A=\"q\"trail\n",
            Rule::UnterminatedQuote => "A=\"x\nB=2\n",
            Rule::SingleQuoteInterpolation => "B=x\nA='${B}'\n",
            Rule::CommentAfterEmpty => "A= # c\n",
            Rule::CommentSpacing => "A=x  # it's\nB=2\n",
            Rule::CommentHash => "A=x # a # b\n",
        }
    }

    pub fn from_code(s: &str) -> Option<Rule> {
        Rule::ALL.into_iter().find(|r| r.code().eq_ignore_ascii_case(s) || r.name() == s)
    }
}

impl core::fmt::Display for Rule {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(f, "{} {}", self.code(), self.name())
    }
}
