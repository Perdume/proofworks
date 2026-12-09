//! Syntax that mail software is documented to route, rewrite or display in
//! surprising ways. A hazard is not an error: `"a b"@example.com` is a valid
//! address with a quoted local part. It is a place where two components are
//! likely to disagree.
//!
//! The scan is lexical: it tracks quoted strings (with backslash escapes),
//! comments (nested, outside quotes) and brackets, and takes the local part to
//! be everything before the last `@` outside them.
use alloc::vec::Vec;

/// What was found.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum HazardKind {
    /// `%` in the local part: the "percent hack" (`user%host@relay`), which
    /// sendmail-style relays route to `user@host` (RFC 1123 §5.2.16, RFC 5321
    /// Appendix C).
    PercentHack,
    /// `!` in the local part: a UUCP bang path (`host!user@relay`).
    BangPath,
    /// An RFC 2047 encoded word (`=?charset?q?...?=`), which header decoders
    /// turn into other characters, `@` and `<` included.
    EncodedWord,
    /// A quoted string in the local part.
    QuotedLocal,
    /// `@` inside a quoted string: the address has more than one `@`.
    QuotedAt,
    /// A comment `(...)` outside quotes: some parsers drop it, some keep it,
    /// some stop at it.
    Comment,
    /// More than one `@` outside quotes, comments and brackets.
    MultipleAt,
    /// `,` or `;` outside quotes and comments: an address list or a group,
    /// which a parser asked for one address may cut anywhere.
    AddressList,
    /// An obsolete source route (`<@a,@b:user@c>`) or a `:` that may start one.
    SourceRoute,
    /// `<` or `>`: a display-name form, not a bare address.
    AngleBracket,
    /// A domain literal `[...]` (an IP address instead of a host name), or a
    /// stray bracket.
    DomainLiteral,
    /// A backslash outside quotes.
    Backslash,
    /// Space or tab outside quotes and comments.
    Whitespace,
    /// CR or LF anywhere: header or SMTP command injection.
    LineBreak,
    /// NUL anywhere: C-string truncation.
    Nul,
    /// Another control character (U+0001-U+001F except CR, LF, U+007F, U+0080-U+009F).
    Control,
    /// A local part that starts or ends with `.`, or has `..`.
    DotPlacement,
    /// Non-ASCII characters (needs SMTPUTF8 / RFC 6532 to be valid).
    NonAscii,
    /// A character that Unicode case folding or IDNA mapping turns into ASCII
    /// (`ſ` U+017F, `K` U+212A, `İ` U+0130, `ı` U+0131) or into something else
    /// (fullwidth forms, `ß`): validators that fold disagree with ones that do not.
    Folding,
    /// An invisible character: zero-width (U+200B-U+200D, U+2060, U+FEFF), soft
    /// hyphen (U+00AD), or a bidi control (U+200E, U+200F, U+202A-U+202E,
    /// U+2066-U+2069).
    Invisible,
    /// A Unicode dot or at sign (`。` U+3002, `．` U+FF0E, `｡` U+FF61, `＠` U+FF20)
    /// that IDNA or NFKC maps to ASCII.
    LookalikeSeparator,
    /// A domain label starting with `xn--` (an A-label, shown decoded by some
    /// software).
    Punycode,
}

impl HazardKind {
    /// Every kind, in declaration order.
    pub const ALL: [HazardKind; 22] = [
        HazardKind::PercentHack,
        HazardKind::BangPath,
        HazardKind::EncodedWord,
        HazardKind::QuotedLocal,
        HazardKind::QuotedAt,
        HazardKind::Comment,
        HazardKind::MultipleAt,
        HazardKind::AddressList,
        HazardKind::SourceRoute,
        HazardKind::AngleBracket,
        HazardKind::DomainLiteral,
        HazardKind::Backslash,
        HazardKind::Whitespace,
        HazardKind::LineBreak,
        HazardKind::Nul,
        HazardKind::Control,
        HazardKind::DotPlacement,
        HazardKind::NonAscii,
        HazardKind::Folding,
        HazardKind::Invisible,
        HazardKind::LookalikeSeparator,
        HazardKind::Punycode,
    ];

    /// A short kebab-case name.
    pub fn name(self) -> &'static str {
        match self {
            HazardKind::PercentHack => "percent-hack",
            HazardKind::BangPath => "bang-path",
            HazardKind::EncodedWord => "encoded-word",
            HazardKind::QuotedLocal => "quoted-local",
            HazardKind::QuotedAt => "quoted-at",
            HazardKind::Comment => "comment",
            HazardKind::MultipleAt => "multiple-at",
            HazardKind::AddressList => "address-list",
            HazardKind::SourceRoute => "source-route",
            HazardKind::AngleBracket => "angle-bracket",
            HazardKind::DomainLiteral => "domain-literal",
            HazardKind::Backslash => "backslash",
            HazardKind::Whitespace => "whitespace",
            HazardKind::LineBreak => "line-break",
            HazardKind::Nul => "nul",
            HazardKind::Control => "control",
            HazardKind::DotPlacement => "dot-placement",
            HazardKind::NonAscii => "non-ascii",
            HazardKind::Folding => "folding",
            HazardKind::Invisible => "invisible",
            HazardKind::LookalikeSeparator => "lookalike-separator",
            HazardKind::Punycode => "punycode",
        }
    }

    /// How likely the construct is to make two components act on different
    /// mailboxes. `High`: relays route it or decoders turn it into another
    /// address (percent hack, bang path, encoded word, `@` in quotes, several
    /// `@`, lists, source routes, line breaks, NUL, Unicode `@` and `.`).
    /// `Medium`: parsers handle it inconsistently (comments, brackets,
    /// backslashes, whitespace, other controls, folding, invisible characters).
    /// `Low`: valid syntax that some software rejects or displays differently.
    pub fn severity(self) -> Severity {
        use HazardKind::*;
        match self {
            PercentHack | BangPath | EncodedWord | QuotedAt | MultipleAt | AddressList | SourceRoute | LineBreak
            | Nul | LookalikeSeparator => Severity::High,
            Comment | AngleBracket | DomainLiteral | Backslash | Whitespace | Control | Folding | Invisible => {
                Severity::Medium
            }
            QuotedLocal | DotPlacement | NonAscii | Punycode => Severity::Low,
        }
    }

    /// One sentence on what the construct is and why it is a hazard.
    pub fn describe(self) -> &'static str {
        match self {
            HazardKind::PercentHack => "'%' in the local part: relays may route user%host@relay to user@host",
            HazardKind::BangPath => "'!' in the local part: a UUCP bang path that relays may route",
            HazardKind::EncodedWord => "an RFC 2047 encoded word, which header decoders turn into other characters",
            HazardKind::QuotedLocal => "a quoted local part, which many validators reject or unquote",
            HazardKind::QuotedAt => "'@' inside a quoted string: parsers split at different '@'",
            HazardKind::Comment => "a comment, which parsers drop, keep, or stop at",
            HazardKind::MultipleAt => "more than one '@': parsers split at different '@'",
            HazardKind::AddressList => "',' or ';': an address list or group that a single-address parser may cut",
            HazardKind::SourceRoute => "an obsolete source route or ':' that may start one",
            HazardKind::AngleBracket => "'<' or '>': a display-name form, not a bare address",
            HazardKind::DomainLiteral => "a domain literal or stray bracket instead of a host name",
            HazardKind::Backslash => "a backslash outside quotes",
            HazardKind::Whitespace => "space or tab outside quotes and comments",
            HazardKind::LineBreak => "CR or LF: header or SMTP command injection",
            HazardKind::Nul => "NUL: C-string truncation",
            HazardKind::Control => "a control character",
            HazardKind::DotPlacement => "a local part that starts or ends with '.' or has '..'",
            HazardKind::NonAscii => "non-ASCII characters, valid only with SMTPUTF8",
            HazardKind::Folding => "a character that case folding or IDNA maps to another (ſ, K, İ, ı, ß, fullwidth)",
            HazardKind::Invisible => "an invisible zero-width, soft hyphen or bidi control character",
            HazardKind::LookalikeSeparator => "a Unicode '@' or '.' that IDNA or NFKC maps to ASCII",
            HazardKind::Punycode => "an xn-- label, which some software shows decoded",
        }
    }
}

/// A hazard's severity, as in the `--json` findings of the command line tool.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Severity {
    /// Valid syntax that some software rejects or displays differently.
    Low,
    /// Syntax that parsers handle inconsistently.
    Medium,
    /// Syntax that relays route or decoders turn into another address.
    High,
}

impl Severity {
    /// `low`, `medium` or `high`.
    pub fn name(self) -> &'static str {
        match self {
            Severity::Low => "low",
            Severity::Medium => "medium",
            Severity::High => "high",
        }
    }
}

/// One hazard and the byte offset of its first occurrence.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Hazard {
    /// What.
    pub kind: HazardKind,
    /// Byte offset in the input.
    pub at: usize,
}

fn is_folding(c: char) -> bool {
    matches!(c, '\u{17f}' | '\u{212a}' | '\u{130}' | '\u{131}' | '\u{df}' | '\u{ff01}'..='\u{ff5e}')
        && !matches!(c, '\u{ff0e}' | '\u{ff20}')
}
fn is_invisible(c: char) -> bool {
    matches!(
        c,
        '\u{200b}'..='\u{200f}' | '\u{2060}' | '\u{feff}' | '\u{ad}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}'
    )
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Ctx {
    Plain,
    Quoted,
    Comment,
    /// A backslash-escaped character outside quotes and comments.
    Escaped,
}

/// Every hazard in `s`, each kind once (at its first occurrence), in input order.
pub fn scan(s: &str) -> Vec<Hazard> {
    let mut found: Vec<Hazard> = Vec::new();
    let mut add = |kind: HazardKind, at: usize| {
        if !found.iter().any(|h| h.kind == kind) {
            found.push(Hazard { kind, at });
        }
    };
    // pass 1: characters with their lexical context
    let (mut quoted, mut esc, mut depth, mut bracket) = (false, false, 0usize, false);
    let mut chars: Vec<(usize, char, Ctx)> = Vec::new();
    for (i, c) in s.char_indices() {
        match c {
            '\r' | '\n' => add(HazardKind::LineBreak, i),
            '\0' => add(HazardKind::Nul, i),
            '\u{1}'..='\u{8}' | '\u{b}' | '\u{c}' | '\u{e}'..='\u{1f}' | '\u{7f}'..='\u{9f}' => {
                add(HazardKind::Control, i)
            }
            '\u{3002}' | '\u{ff0e}' | '\u{ff61}' | '\u{ff20}' => add(HazardKind::LookalikeSeparator, i),
            c if is_invisible(c) => add(HazardKind::Invisible, i),
            c if is_folding(c) => add(HazardKind::Folding, i),
            _ => {}
        }
        if !c.is_ascii() {
            add(HazardKind::NonAscii, i);
        }
        let ctx = if quoted {
            Ctx::Quoted
        } else if depth > 0 {
            Ctx::Comment
        } else {
            Ctx::Plain
        };
        if esc {
            esc = false;
            chars.push((i, c, if ctx == Ctx::Plain { Ctx::Escaped } else { ctx }));
            continue;
        }
        match ctx {
            Ctx::Escaped => {}
            Ctx::Quoted => match c {
                '\\' => esc = true,
                '"' => quoted = false,
                '@' => add(HazardKind::QuotedAt, i),
                _ => {}
            },
            Ctx::Comment => match c {
                '\\' => esc = true,
                '(' => depth += 1,
                ')' => depth -= 1,
                _ => {}
            },
            Ctx::Plain => match c {
                '"' => quoted = true,
                '(' => {
                    depth = 1;
                    add(HazardKind::Comment, i);
                }
                ')' => add(HazardKind::Comment, i),
                '\\' => {
                    add(HazardKind::Backslash, i);
                    esc = true;
                }
                '[' => {
                    bracket = true;
                    add(HazardKind::DomainLiteral, i);
                }
                ']' => {
                    bracket = false;
                    add(HazardKind::DomainLiteral, i);
                }
                ',' | ';' => add(HazardKind::AddressList, i),
                '<' | '>' => add(HazardKind::AngleBracket, i),
                ' ' | '\t' => add(HazardKind::Whitespace, i),
                ':' if !bracket => add(HazardKind::SourceRoute, i),
                _ => {}
            },
        }
        // the opening quote and parenthesis belong to their construct
        let ctx = match (ctx, c) {
            (Ctx::Plain, '"') => Ctx::Quoted,
            (Ctx::Plain, '(') => Ctx::Comment,
            _ => ctx,
        };
        chars.push((i, c, if bracket && ctx == Ctx::Plain && c != '[' { Ctx::Comment } else { ctx }));
    }
    // the mailbox's local part: after the last plain '<', ':' or ',' and before
    // the last plain '@' (brackets count as comments here)
    let plain_ats: Vec<usize> = chars.iter().filter(|x| x.2 == Ctx::Plain && x.1 == '@').map(|x| x.0).collect();
    let local_end = plain_ats.last().copied().unwrap_or(s.len());
    let local_start = chars
        .iter()
        .filter(|x| x.2 == Ctx::Plain && x.0 < local_end && matches!(x.1, '<' | ':' | ','))
        .map(|x| x.0 + 1)
        .next_back()
        .unwrap_or(0);
    if let Some(&second) = plain_ats.iter().filter(|&&a| a >= local_start).nth(1) {
        add(HazardKind::MultipleAt, second);
    }
    let mut dots = alloc::string::String::new();
    for &(i, c, ctx) in chars.iter().filter(|x| x.0 >= local_start && x.0 < local_end) {
        match (ctx, c) {
            (Ctx::Plain, '%') => add(HazardKind::PercentHack, i),
            (Ctx::Plain, '!') => add(HazardKind::BangPath, i),
            (Ctx::Quoted, _) => add(HazardKind::QuotedLocal, i),
            _ => {}
        }
        if ctx != Ctx::Comment && !(ctx == Ctx::Plain && (c == ' ' || c == '\t')) {
            dots.push(if c == '.' && ctx == Ctx::Plain { '.' } else { 'x' });
        }
    }
    if dots.starts_with('.') || dots.ends_with('.') || dots.contains("..") {
        add(HazardKind::DotPlacement, local_start);
    }
    if let Some(i) = s.find("=?") {
        if s[i + 2..].contains("?=") {
            add(HazardKind::EncodedWord, i);
        }
    }
    if let Some(&last) = plain_ats.last() {
        let start = last + 1;
        let mut label = start;
        let end = core::iter::once((s.len() - start, '.'));
        for (i, c) in s[start..].char_indices().chain(end) {
            if matches!(c, '.' | '\u{3002}' | '\u{ff0e}' | '\u{ff61}') {
                let l = s[label..start + i].trim_start_matches([' ', '[']).as_bytes();
                if l.len() >= 4 && l[..4].eq_ignore_ascii_case(b"xn--") {
                    add(HazardKind::Punycode, label);
                }
                label = start + i + c.len_utf8();
            }
        }
    }
    found.sort_by_key(|h| (h.at, h.kind));
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kinds(s: &str) -> Vec<&'static str> {
        scan(s).iter().map(|h| h.kind.name()).collect()
    }

    #[test]
    fn names_severities_descriptions() {
        let mut names: Vec<&str> = HazardKind::ALL.iter().map(|k| k.name()).collect();
        names.sort();
        names.dedup();
        assert_eq!(names.len(), HazardKind::ALL.len());
        for k in HazardKind::ALL {
            assert!(!k.describe().is_empty() && k.describe().len() < 100, "{k:?}");
        }
        assert_eq!(HazardKind::QuotedAt.severity(), Severity::High);
        assert_eq!(HazardKind::Comment.severity(), Severity::Medium);
        assert_eq!(HazardKind::Punycode.severity().name(), "low");
    }

    #[test]
    fn plain_has_none() {
        assert!(scan("user@example.com").is_empty());
        assert!(scan("first.last+tag@sub.example.co").is_empty());
    }

    #[test]
    fn each_kind() {
        assert_eq!(kinds("a%b.c@relay"), ["percent-hack"]);
        assert_eq!(kinds("host!user@relay"), ["bang-path"]);
        assert_eq!(kinds("=?utf-8?q?a?=@x"), ["encoded-word"]);
        assert_eq!(kinds("\"a@b\"@c"), ["quoted-local", "quoted-at"]);
        assert_eq!(kinds("a(b)@c"), ["comment"]);
        assert_eq!(kinds("a@b@c"), ["multiple-at"]);
        assert_eq!(kinds("a@b, c@d"), ["address-list", "whitespace"]);
        assert_eq!(kinds("a@b]"), ["domain-literal"]);
        assert_eq!(kinds("<@a:b@c>"), ["angle-bracket", "source-route"]);
        assert_eq!(kinds("a@[1.2.3.4]"), ["domain-literal"]);
        assert_eq!(kinds("a@[IPv6:::1]"), ["domain-literal"]);
        assert_eq!(kinds("a\\b@c"), ["backslash"]);
        assert_eq!(kinds("a b@c"), ["whitespace"]);
        assert_eq!(kinds("a@b\r\nc"), ["line-break"]);
        assert_eq!(kinds("a\0@b"), ["nul"]);
        assert_eq!(kinds("a\u{1}@b"), ["control"]);
        assert_eq!(kinds(".a@b"), ["dot-placement"]);
        assert_eq!(kinds("a..b@c"), ["dot-placement"]);
        assert_eq!(kinds("é@b"), ["non-ascii"]);
        assert_eq!(kinds("a@\u{17f}.com"), ["non-ascii", "folding"]);
        assert_eq!(kinds("a\u{200b}@b"), ["non-ascii", "invisible"]);
        assert_eq!(kinds("a@b\u{3002}com"), ["non-ascii", "lookalike-separator"]);
        assert_eq!(kinds("a@xn--bcher-kva.de"), ["punycode"]);
    }

    #[test]
    fn quoted_specials_are_not_hazards_of_their_own() {
        assert_eq!(kinds("\"a%b!c\"@d"), ["quoted-local"]);
        assert_eq!(kinds("\"a b\"@d"), ["quoted-local"]);
        assert_eq!(kinds("Name <a%b@c>"), ["whitespace", "angle-bracket", "percent-hack"]);
    }
}
