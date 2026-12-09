//! RFC 5321 §4.1.2 `Mailbox`: the address in `MAIL FROM:<...>` and
//! `RCPT TO:<...>`, with the size limits of §4.5.3.1 and, optionally, the
//! SMTPUTF8 extension of RFC 6531 §3.3.
//!
//! ```text
//! Mailbox         = Local-part "@" ( Domain / address-literal )
//! Local-part      = Dot-string / Quoted-string
//! Dot-string      = Atom *("." Atom)
//! Quoted-string   = DQUOTE *QcontentSMTP DQUOTE
//! QcontentSMTP    = qtextSMTP / quoted-pairSMTP
//! quoted-pairSMTP = %d92 %d32-126
//! qtextSMTP       = %d32-33 / %d35-91 / %d93-126
//! Domain          = sub-domain *("." sub-domain)
//! sub-domain      = Let-dig [Ldh-str]
//! address-literal = "[" ( IPv4-address-literal / IPv6-address-literal /
//!                         General-address-literal ) "]"
//! ```
//!
//! ABNF string literals are case-insensitive (RFC 5234 §2.3), so `[ipv6:::1]`
//! is an IPv6 literal. A `General-address-literal` tag "MUST be ... registered
//! with IANA"; the registry holds only `IPv6`, so other tags are rejected
//! unless [`Options::unregistered_tags`] is set, and an `IPv6:` literal must hold
//! an `IPv6-addr` (it cannot fall back to the general form).
//!
//! Limits (§4.5.3.1): local part ≤ 64 octets, domain ≤ 255 octets, the whole
//! mailbox ≤ 254 octets (the path, with its angle brackets, ≤ 256), and each
//! DNS label ≤ 63 octets (RFC 1035 §2.3.4).
//!
//! With [`Options::smtputf8`], `atext` and `qtextSMTP` also take non-ASCII
//! characters and a `sub-domain` may be a U-label. The U-label check is
//! structural: letters, digits and hyphens in ASCII plus non-ASCII characters
//! that are not white space or controls, no hyphen at either end, no `--` in
//! positions 3-4, and an A-label (`xn--` + Punycode) of at most 63 octets.
//! IDNA2008 code point validity (RFC 5892), normalization, bidi and contextual
//! rules are not checked.
use alloc::string::String;
use alloc::vec::Vec;
use core::fmt;

/// Which grammar to accept.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct Options {
    /// RFC 6531 SMTPUTF8: non-ASCII characters in the local part and U-labels
    /// in the domain.
    pub smtputf8: bool,
    /// Accept `General-address-literal`s whose tag is not registered with IANA.
    pub unregistered_tags: bool,
    /// Do not enforce the length limits.
    pub no_limits: bool,
}

/// A parsed `Mailbox`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Mailbox {
    /// The local part's value: for a `Quoted-string`, without the quotes and
    /// with each quoted pair replaced by its character.
    pub local: String,
    /// The local part was a `Quoted-string`.
    pub quoted: bool,
    /// The domain.
    pub domain: Domain,
}

/// The domain of a [`Mailbox`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Domain {
    /// A host name, as written.
    Name(String),
    /// `[d.d.d.d]`.
    Ipv4([u8; 4]),
    /// `[IPv6:...]`, the text after the tag.
    Ipv6(String),
    /// `[tag:content]` with another tag (only with [`Options::unregistered_tags`]).
    General {
        /// The tag.
        tag: String,
        /// The text after the colon.
        content: String,
    },
}

impl fmt::Display for Domain {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Domain::Name(n) => f.write_str(n),
            Domain::Ipv4(a) => write!(f, "[{}.{}.{}.{}]", a[0], a[1], a[2], a[3]),
            Domain::Ipv6(a) => write!(f, "[IPv6:{a}]"),
            Domain::General { tag, content } => write!(f, "[{tag}:{content}]"),
        }
    }
}

impl Mailbox {
    /// The mailbox in its preferred form: the local part as a `Dot-string` when
    /// its value is one, otherwise as a `Quoted-string` with only `"` and `\`
    /// escaped (§4.1.2: "SHOULD use the Dot-string form").
    pub fn canonical(&self) -> String {
        let mut out = String::new();
        if is_dot_string(&self.local, true) {
            out.push_str(&self.local);
        } else {
            out.push('"');
            for c in self.local.chars() {
                if c == '"' || c == '\\' {
                    out.push('\\');
                }
                out.push(c);
            }
            out.push('"');
        }
        out.push('@');
        out.push_str(&alloc::format!("{}", self.domain));
        out
    }
}

/// Why a string is not a `Mailbox`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Error {
    /// Byte offset where parsing stopped.
    pub at: usize,
    /// What was wrong there.
    pub kind: ErrorKind,
}

/// The kinds of [`Error`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ErrorKind {
    /// Expected a local part (atom or quoted string).
    LocalPart,
    /// A dot not between two atoms.
    Dot,
    /// Expected `@`.
    At,
    /// Expected a domain (`sub-domain` or `[address-literal]`).
    Domain,
    /// A `sub-domain` that is not `Let-dig [Ldh-str]` (or a U-label).
    Label,
    /// An address literal that is not IPv4, `IPv6:` + IPv6, or `tag:content`.
    AddressLiteral,
    /// A general address literal whose tag is not registered with IANA.
    UnregisteredTag,
    /// A quoted string without its closing quote.
    UnterminatedQuote,
    /// A character not allowed at this place.
    Char,
    /// Text after the mailbox.
    Trailing,
    /// The local part is longer than 64 octets.
    LocalTooLong,
    /// The domain is longer than 255 octets.
    DomainTooLong,
    /// A DNS label is longer than 63 octets.
    LabelTooLong,
    /// The mailbox is longer than 254 octets.
    TooLong,
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let what = match self.kind {
            ErrorKind::LocalPart => "expected a local part (atom or quoted string)",
            ErrorKind::Dot => "a dot must sit between two atoms",
            ErrorKind::At => "expected '@'",
            ErrorKind::Domain => "expected a domain name or [address literal]",
            ErrorKind::Label => "domain labels are letters, digits and inner hyphens",
            ErrorKind::AddressLiteral => "not an IPv4, IPv6 or general address literal",
            ErrorKind::UnregisteredTag => "address literal tag not registered with IANA",
            ErrorKind::UnterminatedQuote => "unterminated quoted string",
            ErrorKind::Char => "character not allowed here",
            ErrorKind::Trailing => "unexpected text after the mailbox",
            ErrorKind::LocalTooLong => "local part longer than 64 octets",
            ErrorKind::DomainTooLong => "domain longer than 255 octets",
            ErrorKind::LabelTooLong => "domain label longer than 63 octets",
            ErrorKind::TooLong => "mailbox longer than 254 octets",
        };
        write!(f, "{what} (at byte {})", self.at)
    }
}

fn is_atext(c: char, utf8: bool) -> bool {
    c.is_ascii_alphanumeric() || "!#$%&'*+-/=?^_`{|}~".contains(c) || (utf8 && !c.is_ascii())
}

fn is_dot_string(s: &str, utf8: bool) -> bool {
    !s.is_empty() && s.split('.').all(|a| !a.is_empty() && a.chars().all(|c| is_atext(c, utf8)))
}

fn is_ldh_label(l: &str) -> bool {
    let b = l.as_bytes();
    !b.is_empty()
        && b[0].is_ascii_alphanumeric()
        && b[b.len() - 1].is_ascii_alphanumeric()
        && b.iter().all(|&c| c.is_ascii_alphanumeric() || c == b'-')
}

/// The structural U-label check described in the module documentation.
pub fn is_u_label_shape(l: &str) -> bool {
    if l.is_ascii() || l.starts_with('-') || l.ends_with('-') {
        return false;
    }
    let ok =
        |c: char| c.is_ascii_alphanumeric() || c == '-' || (!c.is_ascii() && !c.is_whitespace() && !c.is_control());
    if !l.chars().all(ok) {
        return false;
    }
    let cs: Vec<char> = l.chars().take(4).collect();
    if cs.len() == 4 && cs[2] == '-' && cs[3] == '-' {
        return false;
    }
    matches!(punycode_encode(l), Some(p) if 4 + p.len() <= 63)
}

/// RFC 3492 Punycode encoding (no `xn--` prefix, no case mapping).
pub fn punycode_encode(input: &str) -> Option<String> {
    const BASE: u32 = 36;
    const TMIN: u32 = 1;
    const TMAX: u32 = 26;
    fn adapt(mut delta: u32, points: u32, first: bool) -> u32 {
        delta = if first { delta / 700 } else { delta / 2 };
        delta += delta / points;
        let mut k = 0;
        while delta > ((BASE - TMIN) * TMAX) / 2 {
            delta /= BASE - TMIN;
            k += BASE;
        }
        k + (BASE - TMIN + 1) * delta / (delta + 38)
    }
    fn digit(d: u32) -> char {
        (if d < 26 { b'a' + d as u8 } else { b'0' + (d - 26) as u8 }) as char
    }
    let cps: Vec<u32> = input.chars().map(u32::from).collect();
    let mut out: String = input.chars().filter(char::is_ascii).collect();
    let b = out.len() as u32;
    if b > 0 {
        out.push('-');
    }
    let (mut n, mut delta, mut bias, mut h) = (128u32, 0u32, 72u32, b);
    while (h as usize) < cps.len() {
        let m = cps.iter().copied().filter(|&c| c >= n).min()?;
        delta = delta.checked_add((m - n).checked_mul(h + 1)?)?;
        n = m;
        for &c in &cps {
            if c < n {
                delta = delta.checked_add(1)?;
            }
            if c == n {
                let mut q = delta;
                let mut k = BASE;
                loop {
                    let t = if k <= bias {
                        TMIN
                    } else if k >= bias + TMAX {
                        TMAX
                    } else {
                        k - bias
                    };
                    if q < t {
                        break;
                    }
                    out.push(digit(t + (q - t) % (BASE - t)));
                    q = (q - t) / (BASE - t);
                    k += BASE;
                }
                out.push(digit(q));
                bias = adapt(delta, h + 1, h == b);
                delta = 0;
                h += 1;
            }
        }
        delta = delta.checked_add(1)?;
        n += 1;
    }
    Some(out)
}

fn err<T>(at: usize, kind: ErrorKind) -> Result<T, Error> {
    Err(Error { at, kind })
}

/// Parse `s` as an RFC 5321 `Mailbox`.
pub fn parse_mailbox(s: &str, o: Options) -> Result<Mailbox, Error> {
    let utf8 = o.smtputf8;
    // Local-part
    let (local, quoted, at) = if s.starts_with('"') {
        let mut v = String::new();
        let mut it = s.char_indices().skip(1);
        let end = loop {
            match it.next() {
                None => return err(0, ErrorKind::UnterminatedQuote),
                Some((i, '"')) => break i + 1,
                Some((i, '\\')) => match it.next() {
                    Some((_, c)) if (' '..='~').contains(&c) => v.push(c),
                    _ => return err(i, ErrorKind::Char),
                },
                Some((_, c)) if c == ' ' || c == '!' || ('#'..='[').contains(&c) || (']'..='~').contains(&c) => {
                    v.push(c)
                }
                Some((_, c)) if utf8 && !c.is_ascii() => v.push(c),
                Some((i, _)) => return err(i, ErrorKind::Char),
            }
        };
        (v, true, end)
    } else {
        let end = s.find(|c: char| !(is_atext(c, utf8) || c == '.')).unwrap_or(s.len());
        let d = &s[..end];
        if d.is_empty() {
            return err(0, ErrorKind::LocalPart);
        }
        if !is_dot_string(d, utf8) {
            let at = d.find("..").map(|i| i + 1).unwrap_or(if d.starts_with('.') { 0 } else { d.len() - 1 });
            return err(at, ErrorKind::Dot);
        }
        (String::from(d), false, end)
    };
    if !s[at..].starts_with('@') {
        return err(at, if at == s.len() || quoted { ErrorKind::At } else { ErrorKind::Char });
    }
    let ds = at + 1;
    let dom = &s[ds..];
    let domain = if let Some(lit) = dom.strip_prefix('[') {
        let close = match lit.find(']') {
            Some(c) => c,
            None => return err(ds, ErrorKind::AddressLiteral),
        };
        if ds + 1 + close + 1 != s.len() {
            return err(ds + 1 + close + 1, ErrorKind::Trailing);
        }
        address_literal(&lit[..close], o).map_err(|kind| Error { at: ds, kind })?
    } else {
        let mut pos = ds;
        for l in dom.split('.') {
            let fine = if l.is_ascii() { is_ldh_label(l) } else { utf8 && is_u_label_shape(l) };
            if !fine {
                let bad = l.find(|c: char| !(c.is_ascii_alphanumeric() || c == '-' || (utf8 && !c.is_ascii())));
                return match (l.is_empty(), bad) {
                    (true, _) if dom.is_empty() => err(pos, ErrorKind::Domain),
                    (true, _) => err(pos, ErrorKind::Dot),
                    (false, Some(b)) => err(pos + b, ErrorKind::Char),
                    (false, None) => err(pos, ErrorKind::Label),
                };
            }
            if !o.no_limits && l.len() > 63 && l.is_ascii() {
                return err(pos, ErrorKind::LabelTooLong);
            }
            pos += l.len() + 1;
        }
        Domain::Name(String::from(dom))
    };
    if !o.no_limits {
        if at > 64 {
            return err(0, ErrorKind::LocalTooLong);
        }
        if s.len() - ds > 255 {
            return err(ds, ErrorKind::DomainTooLong);
        }
        if s.len() > 254 {
            return err(0, ErrorKind::TooLong);
        }
    }
    Ok(Mailbox { local, quoted, domain })
}

fn address_literal(t: &str, o: Options) -> Result<Domain, ErrorKind> {
    if crate::ip::rfc5321_ipv4(t) {
        let mut a = [0u8; 4];
        for (k, p) in t.split('.').enumerate() {
            a[k] = p.parse().map_err(|_| ErrorKind::AddressLiteral)?;
        }
        return Ok(Domain::Ipv4(a));
    }
    let (tag, content) = match t.find(':') {
        Some(i) => (&t[..i], &t[i + 1..]),
        None => return Err(ErrorKind::AddressLiteral),
    };
    if tag.eq_ignore_ascii_case("IPv6") {
        return if crate::ip::rfc5321_ipv6(content) {
            Ok(Domain::Ipv6(String::from(content)))
        } else {
            Err(ErrorKind::AddressLiteral)
        };
    }
    // Standardized-tag = Ldh-str; 1*dcontent
    let tag_ok = !tag.is_empty()
        && tag.as_bytes()[tag.len() - 1].is_ascii_alphanumeric()
        && tag.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'-');
    let content_ok = !content.is_empty() && content.bytes().all(|c| matches!(c, 33..=90 | 94..=126));
    if !tag_ok || !content_ok {
        return Err(ErrorKind::AddressLiteral);
    }
    if !o.unregistered_tags {
        return Err(ErrorKind::UnregisteredTag);
    }
    Ok(Domain::General { tag: String::from(tag), content: String::from(content) })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ok(s: &str) -> bool {
        parse_mailbox(s, Options::default()).is_ok()
    }

    #[test]
    fn punycode_rfc3492_samples() {
        assert_eq!(punycode_encode("bücher").unwrap(), "bcher-kva");
        assert_eq!(punycode_encode("münchen").unwrap(), "mnchen-3ya");
        // RFC 3492 §7.1 (L) Japanese
        assert_eq!(punycode_encode("3年B組金八先生").unwrap(), "3B-ww4c5e180e575a65lsy2b");
        // (A) Arabic (Egyptian)
        let a: String = [
            0x0644u32, 0x064A, 0x0647, 0x0645, 0x0627, 0x0628, 0x062A, 0x0643, 0x0644, 0x0645, 0x0648, 0x0634, 0x0639,
            0x0631, 0x0628, 0x064A, 0x061F,
        ]
        .iter()
        .map(|&c| char::from_u32(c).unwrap())
        .collect();
        assert_eq!(punycode_encode(&a).unwrap(), "egbpdaj6bu4bxfgehfvwxn");
    }

    #[test]
    fn basics() {
        assert!(ok("user@example.com"));
        assert!(ok("\"john doe\"@example.com"));
        assert!(ok("\"a\\\"b\"@x"));
        assert!(ok("a@[192.0.2.1]"));
        assert!(ok("a@[IPv6:2001:db8::1]"));
        assert!(ok("a@[ipv6:::1]"));
        assert!(ok("a@[IPv6:::192.0.2.1]"));
        assert!(!ok("a@[IPv6:1:2:3:4:5:6:7]"));
        assert!(!ok("a@[x:y]"));
        assert!(parse_mailbox("a@[x:y]", Options { unregistered_tags: true, ..Options::default() }).is_ok());
        assert!(!ok("a..b@x"));
        assert!(!ok("a@-x.com"));
        assert!(!ok("a@x-.com"));
        assert!(ok("a@1.2.3.999"));
        assert!(!ok("a@[1.2.3.999]"));
        assert!(!ok("a@x."));
        assert!(!ok("(c)a@x"));
        assert!(!ok("\"a\tb\"@x"));
        assert!(!ok("é@x"));
        let u = Options { smtputf8: true, ..Options::default() };
        assert!(parse_mailbox("é@bücher.de", u).is_ok());
        assert!(parse_mailbox("a@ab--ü.de", u).is_err());
        let l64 = "a".repeat(64);
        assert!(ok(&alloc::format!("{l64}@x")));
        assert!(!ok(&alloc::format!("{l64}a@x")));
        assert!(!ok(&alloc::format!("a@{}.com", "b".repeat(64))));
        let d255 = alloc::vec!["b".repeat(63); 4].join(".");
        assert_eq!(
            parse_mailbox(&alloc::format!("a@{d255}"), Options::default()).unwrap_err().kind,
            ErrorKind::TooLong
        );
        let d257 = alloc::format!("a@{d255}.b");
        assert_eq!(parse_mailbox(&d257, Options::default()).unwrap_err().kind, ErrorKind::DomainTooLong);
    }

    #[test]
    fn canonical() {
        let m = parse_mailbox("\"abc\"@x", Options::default()).unwrap();
        assert_eq!(m.canonical(), "abc@x");
        let m = parse_mailbox("\"a\\ b\"@x", Options::default()).unwrap();
        assert_eq!(m.canonical(), "\"a b\"@x");
        let m = parse_mailbox("a@[010.0.0.1]", Options::default()).unwrap();
        assert_eq!(m.canonical(), "a@[10.0.0.1]");
    }
}
