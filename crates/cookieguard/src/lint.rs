//! Checking a `Set-Cookie` header a server sends.
//!
//! [`lint`] reports what a browser will do with the header that the server
//! may not expect (reject it, ignore an attribute, cap a lifetime), and where
//! the header leaves the server grammar of RFC 6265bis §4.1.1.

use crate::build::is_subdomain;
use crate::prefix::{self, Prefix};
use crate::set_cookie::{self, SameSite, SkipReason};
use crate::text::{is_cookie_octet, is_tchar, is_wsp};
use alloc::vec::Vec;

/// How much a [`Lint`] matters.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Severity {
    /// Allowed, but worth knowing.
    Note,
    /// Outside the §4.1.1 server grammar, or an attribute a browser ignores.
    Warning,
    /// A conforming browser rejects the whole cookie.
    Error,
}

/// One observation about a `Set-Cookie` header.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Lint {
    /// The browser ignores the line (§5.6 steps 1 and 5).
    Unparsable(set_cookie::ParseError),
    /// Empty name and empty value (§5.7 step 2).
    Empty,
    /// No name: servers must not produce nameless cookies (§4.1.1).
    Nameless,
    /// The name is not a token (§4.1.1).
    NameNotToken,
    /// The value has bytes outside cookie-octet (§4.1.1), at this offset of
    /// the value.
    ValueNotCookieOctets(usize),
    /// Whitespace around the name or value; browsers trim it (§5.6 step 4).
    Whitespace,
    /// A prefix rule a browser enforces (§5.7 steps 20 to 22).
    Prefix(prefix::Violation),
    /// A prefix in another case than RFC 6265bis spells it (§5.4).
    PrefixCase,
    /// SameSite=None without Secure (§5.7 step 19).
    SameSiteNoneInsecure,
    /// A SameSite value other than Strict, Lax or None: enforcement "Default".
    SameSiteUnknown,
    /// The same attribute more than once; servers must not (§4.1.1), and the
    /// last one wins.
    DuplicateAttribute(&'static str),
    /// An attribute the browser ignores, with why.
    Ignored(&'static str, SkipReason),
    /// Expires parses, but not as an IMF-fixdate (sane-cookie-date).
    ExpiresNotFixdate,
    /// Max-Age is zero or negative, or has a leading zero: allowed by browsers
    /// (zero or less expires the cookie), outside the server grammar.
    MaxAgeNotGrammar,
    /// Path is empty or relative: the browser uses the default-path instead.
    PathNotAbsolute,
    /// Domain starts with `.`, which browsers drop.
    DomainLeadingDot,
    /// Domain is not a host name.
    DomainNotHostName,
    /// Domain has a non-ASCII byte (§5.7 step 8).
    DomainNotAscii,
    /// An empty cookie-av (`;;`).
    EmptyAttribute,
    /// An attribute name RFC 6265bis does not define (an extension-av).
    Extension,
}

impl Lint {
    /// How much it matters.
    pub fn severity(&self) -> Severity {
        match self {
            Lint::Unparsable(_) | Lint::Empty | Lint::Prefix(_) | Lint::SameSiteNoneInsecure | Lint::DomainNotAscii => {
                Severity::Error
            }
            Lint::Nameless
            | Lint::NameNotToken
            | Lint::ValueNotCookieOctets(_)
            | Lint::Whitespace
            | Lint::PrefixCase
            | Lint::SameSiteUnknown
            | Lint::DuplicateAttribute(_)
            | Lint::Ignored(..)
            | Lint::PathNotAbsolute
            | Lint::DomainNotHostName
            | Lint::EmptyAttribute => Severity::Warning,
            Lint::ExpiresNotFixdate | Lint::MaxAgeNotGrammar | Lint::DomainLeadingDot | Lint::Extension => {
                Severity::Note
            }
        }
    }
}

const NAMES: [&str; 7] = ["Expires", "Max-Age", "Domain", "Path", "Secure", "HttpOnly", "SameSite"];

/// Lint a `Set-Cookie` field value.
pub fn lint(line: &[u8]) -> Vec<Lint> {
    let mut out = Vec::new();
    let c = match set_cookie::parse(line) {
        Ok(c) => c,
        Err(e) => {
            out.push(Lint::Unparsable(e));
            return out;
        }
    };
    if c.name.is_empty() && c.value.is_empty() {
        out.push(Lint::Empty);
        return out;
    }
    // The name-value-pair as written.
    let pair = &line[..line.iter().position(|&b| b == b';').unwrap_or(line.len())];
    if c.name.is_empty() {
        out.push(Lint::Nameless);
    } else if !c.name.iter().all(|&b| is_tchar(b)) {
        out.push(Lint::NameNotToken);
    }
    let v = c.value;
    let inner = if v.len() >= 2 && v[0] == b'"' && v[v.len() - 1] == b'"' { &v[1..v.len() - 1] } else { v };
    if let Some(i) = inner.iter().position(|&b| !is_cookie_octet(b)) {
        out.push(Lint::ValueNotCookieOctets(i + (v.len() - inner.len()) / 2));
    }
    let eq = pair.iter().position(|&b| b == b'=');
    let ws = pair.first().is_some_and(|&b| is_wsp(b))
        || pair.last().is_some_and(|&b| is_wsp(b))
        || eq.is_some_and(|k| (k > 0 && is_wsp(pair[k - 1])) || pair.get(k + 1).is_some_and(|&b| is_wsp(b)));
    if ws {
        out.push(Lint::Whitespace);
    }
    // Prefixes, with the path the browser would use when it is not absolute
    // unknown: assume "/" is not the default.
    for v in prefix::check(&c, b"") {
        out.push(Lint::Prefix(v));
    }
    if Prefix::of_ci(c.name).is_some() && Prefix::of_exact(c.name).is_none() {
        out.push(Lint::PrefixCase);
    }
    if c.same_site() == SameSite::None && !c.secure() {
        out.push(Lint::SameSiteNoneInsecure);
    }
    for s in &c.skipped {
        if s.reason == SkipReason::Unknown {
            if s.name.is_empty() && s.value.is_empty() {
                out.push(Lint::EmptyAttribute);
            } else {
                out.push(Lint::Extension);
            }
        } else {
            let n = NAMES.iter().find(|n| s.name.eq_ignore_ascii_case(n.as_bytes())).copied().unwrap_or("?");
            out.push(Lint::Ignored(n, s.reason));
        }
    }
    // Attribute by attribute, as written.
    let mut seen = [0u8; 7];
    let mut rest = &line[pair.len()..];
    while !rest.is_empty() {
        rest = &rest[1..];
        let end = rest.iter().position(|&b| b == b';').unwrap_or(rest.len());
        let av = &rest[..end];
        rest = &rest[end..];
        let (n, val) = match av.iter().position(|&b| b == b'=') {
            Some(k) => (crate::text::trim_wsp(&av[..k]), crate::text::trim_wsp(&av[k + 1..])),
            None => (crate::text::trim_wsp(av), &av[..0]),
        };
        let Some(i) = NAMES.iter().position(|k| n.eq_ignore_ascii_case(k.as_bytes())) else {
            continue;
        };
        seen[i] += 1;
        if seen[i] == 2 {
            out.push(Lint::DuplicateAttribute(NAMES[i]));
        }
        match i {
            0 if crate::date::parse(val).is_some() && !is_fixdate(val) => out.push(Lint::ExpiresNotFixdate),
            1 if !val.is_empty()
                && (val[0] == b'0' || val[0] == b'-')
                && val.iter().skip(1).all(u8::is_ascii_digit) =>
            {
                out.push(Lint::MaxAgeNotGrammar)
            }
            2 => {
                if val.iter().any(|&b| b >= 0x80) {
                    out.push(Lint::DomainNotAscii);
                } else {
                    let d = val.strip_prefix(b".").unwrap_or(val);
                    if val.first() == Some(&b'.') {
                        out.push(Lint::DomainLeadingDot);
                    }
                    if !d.is_empty() && !is_subdomain(d) {
                        out.push(Lint::DomainNotHostName);
                    }
                }
            }
            3 if val.first() != Some(&b'/') => out.push(Lint::PathNotAbsolute),
            6 if !val.is_empty()
                && !(val.eq_ignore_ascii_case(b"lax")
                    || val.eq_ignore_ascii_case(b"strict")
                    || val.eq_ignore_ascii_case(b"none")) =>
            {
                out.push(Lint::SameSiteUnknown)
            }
            6 if val.is_empty() => out.push(Lint::SameSiteUnknown),
            _ => {}
        }
    }
    out
}

/// An IMF-fixdate: `Sun, 06 Nov 1994 08:49:37 GMT`.
fn is_fixdate(v: &[u8]) -> bool {
    let Some(d) = crate::date::parse(v) else { return false };
    crate::date::imf_fixdate(d.unix()).is_some_and(|s| s.as_bytes() == v)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cases() {
        assert!(lint(b"sid=abc; Path=/; Secure; HttpOnly; SameSite=Lax").is_empty());
        let l = lint(b"__Host-sid=1; Secure; Path=/; Domain=example.com");
        assert!(l.contains(&Lint::Prefix(prefix::Violation::HostWithDomain)));
        let l = lint(b"a=b; SameSite=None; Path=/; Path=/x; Max-Age=0; Expires=Sun Nov  6 08:49:37 1994");
        assert!(l.contains(&Lint::SameSiteNoneInsecure));
        assert!(l.contains(&Lint::DuplicateAttribute("Path")));
        assert!(l.contains(&Lint::MaxAgeNotGrammar));
        assert!(l.contains(&Lint::ExpiresNotFixdate));
        assert_eq!(lint(b"=x"), [Lint::Nameless]);
        assert!(lint(b"a = b").contains(&Lint::Whitespace));
    }
}
