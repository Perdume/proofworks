//! The Set-Cookie parsing algorithm of RFC 6265bis §5.6, as a browser runs it.
//!
//! [`parse`] turns a `Set-Cookie` field value into the cookie-name, the
//! cookie-value and the cookie-attribute-list. Deciding whether the cookie is
//! stored is the storage model's job ([`crate::jar`]); this module keeps every
//! attribute, in order, because §5.7 uses "the last attribute with that name".

use crate::date::{self, CookieDate};
use crate::text::{find_forbidden_ctl, trim_wsp};
use alloc::vec::Vec;

/// Most octets a name plus a value may have (§5.6 step 5).
pub const MAX_NAME_VALUE: usize = 4096;
/// Most octets an attribute-value may have (§5.6 step 6 of the attribute loop).
pub const MAX_ATTRIBUTE_VALUE: usize = 1024;

/// Why a browser ignores a `Set-Cookie` before looking at its attributes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ParseError {
    /// The line holds a CTL other than HTAB (§5.6 step 1), at this offset.
    Control {
        /// Offset of the first such byte.
        at: usize,
    },
    /// The name and value together are longer than 4096 octets (§5.6 step 5).
    TooLong {
        /// Length of name plus value.
        len: usize,
    },
}

/// The enforcement a SameSite attribute asks for (§5.6.7).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SameSite {
    /// The value was not None, Strict or Lax.
    Default,
    /// `SameSite=None`.
    None,
    /// `SameSite=Strict`.
    Strict,
    /// `SameSite=Lax`.
    Lax,
}

/// One entry of the cookie-attribute-list (§5.6.1 to §5.6.7).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Attribute<'a> {
    /// A parsed Expires date. The age limit and the earliest representable
    /// date are applied when the cookie is stored.
    Expires(CookieDate),
    /// Max-Age delta-seconds as written (saturated to `i64`).
    MaxAge(i64),
    /// Domain without one leading `.`, lowercased. May be empty.
    Domain(Vec<u8>),
    /// Path. `None` when the value is empty or does not start with `/`, which
    /// means "the default-path of the request-uri" (§5.6.4 step 1).
    Path(Option<&'a [u8]>),
    /// Secure.
    Secure,
    /// HttpOnly.
    HttpOnly,
    /// SameSite.
    SameSite(SameSite),
}

/// A cookie-av that adds nothing to the cookie-attribute-list.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Skipped<'a> {
    /// The attribute-name, trimmed.
    pub name: &'a [u8],
    /// The attribute-value, trimmed.
    pub value: &'a [u8],
    /// Why it was skipped.
    pub reason: SkipReason,
}

/// Why a cookie-av was skipped.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SkipReason {
    /// The attribute-value is longer than 1024 octets.
    ValueTooLong,
    /// Expires did not parse as a cookie-date.
    BadDate,
    /// Max-Age is empty or not `-`? DIGIT+.
    BadMaxAge,
    /// Not one of the seven attribute names.
    Unknown,
}

/// A parsed `Set-Cookie`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SetCookie<'a> {
    /// cookie-name (may be empty: a "nameless" cookie).
    pub name: &'a [u8],
    /// cookie-value.
    pub value: &'a [u8],
    /// The cookie-attribute-list, in order.
    pub attributes: Vec<Attribute<'a>>,
    /// cookie-avs that were ignored, in order.
    pub skipped: Vec<Skipped<'a>>,
}

impl<'a> SetCookie<'a> {
    /// The last attribute the closure picks, as §5.7 reads the list.
    pub fn last<T>(&self, mut f: impl FnMut(&Attribute<'a>) -> Option<T>) -> Option<T> {
        self.attributes.iter().rev().find_map(&mut f)
    }

    /// The Domain attribute §5.7 step 7 uses.
    pub fn domain(&self) -> Option<&[u8]> {
        self.attributes.iter().rev().find_map(|a| match a {
            Attribute::Domain(d) => Some(d.as_slice()),
            _ => None,
        })
    }

    /// The Path attribute §5.7 step 11 uses: `Some(None)` is a Path attribute
    /// that resolves to the default-path.
    pub fn path(&self) -> Option<Option<&'a [u8]>> {
        self.last(|a| match a {
            Attribute::Path(p) => Some(*p),
            _ => None,
        })
    }

    /// The cookie has a Secure attribute.
    pub fn secure(&self) -> bool {
        self.attributes.iter().any(|a| matches!(a, Attribute::Secure))
    }

    /// The cookie has an HttpOnly attribute.
    pub fn http_only(&self) -> bool {
        self.attributes.iter().any(|a| matches!(a, Attribute::HttpOnly))
    }

    /// The same-site-flag of §5.7 step 17: the value of the last SameSite
    /// attribute when it is Strict, Lax or None, else Default.
    ///
    /// §5.6.7 appends "Default" for an unknown value, so a later
    /// `SameSite=bogus` overrides an earlier `SameSite=Lax`, as step 17 reads.
    pub fn same_site(&self) -> SameSite {
        self.last(|a| match a {
            Attribute::SameSite(s) => Some(*s),
            _ => None,
        })
        .unwrap_or(SameSite::Default)
    }
}

/// Run §5.6 on a `Set-Cookie` field value.
pub fn parse(input: &[u8]) -> Result<SetCookie<'_>, ParseError> {
    // Step 1.
    if let Some(at) = find_forbidden_ctl(input) {
        return Err(ParseError::Control { at });
    }
    // Step 2.
    let (pair, mut rest) = match input.iter().position(|&b| b == b';') {
        Some(i) => (&input[..i], &input[i..]),
        None => (input, &input[input.len()..]),
    };
    // Step 3.
    let (name, value) = match pair.iter().position(|&b| b == b'=') {
        None => (&pair[..0], pair),
        Some(i) => (&pair[..i], &pair[i + 1..]),
    };
    // Step 4.
    let (name, value) = (trim_wsp(name), trim_wsp(value));
    // Step 5.
    if name.len() + value.len() > MAX_NAME_VALUE {
        return Err(ParseError::TooLong { len: name.len() + value.len() });
    }
    let mut cookie = SetCookie { name, value, attributes: Vec::new(), skipped: Vec::new() };
    // The unparsed-attributes loop.
    while !rest.is_empty() {
        // Step 2: discard the ';'.
        rest = &rest[1..];
        // Step 3.
        let av = match rest.iter().position(|&b| b == b';') {
            Some(i) => {
                let av = &rest[..i];
                rest = &rest[i..];
                av
            }
            None => core::mem::take(&mut rest),
        };
        // Step 4.
        let (an, avv) = match av.iter().position(|&b| b == b'=') {
            Some(i) => (&av[..i], &av[i + 1..]),
            None => (av, &av[av.len()..]),
        };
        // Step 5.
        let (an, avv) = (trim_wsp(an), trim_wsp(avv));
        let skip = |reason| Skipped { name: an, value: avv, reason };
        // Step 6.
        if avv.len() > MAX_ATTRIBUTE_VALUE {
            cookie.skipped.push(skip(SkipReason::ValueTooLong));
            continue;
        }
        // Step 7.
        let attr = if an.eq_ignore_ascii_case(b"expires") {
            match date::parse(avv) {
                Some(d) => Attribute::Expires(d),
                None => {
                    cookie.skipped.push(skip(SkipReason::BadDate));
                    continue;
                }
            }
        } else if an.eq_ignore_ascii_case(b"max-age") {
            match parse_max_age(avv) {
                Some(n) => Attribute::MaxAge(n),
                None => {
                    cookie.skipped.push(skip(SkipReason::BadMaxAge));
                    continue;
                }
            }
        } else if an.eq_ignore_ascii_case(b"domain") {
            let d = avv.strip_prefix(b".").unwrap_or(avv);
            Attribute::Domain(d.to_ascii_lowercase())
        } else if an.eq_ignore_ascii_case(b"path") {
            Attribute::Path(if avv.first() == Some(&b'/') { Some(avv) } else { None })
        } else if an.eq_ignore_ascii_case(b"secure") {
            Attribute::Secure
        } else if an.eq_ignore_ascii_case(b"httponly") {
            Attribute::HttpOnly
        } else if an.eq_ignore_ascii_case(b"samesite") {
            Attribute::SameSite(if avv.eq_ignore_ascii_case(b"none") {
                SameSite::None
            } else if avv.eq_ignore_ascii_case(b"strict") {
                SameSite::Strict
            } else if avv.eq_ignore_ascii_case(b"lax") {
                SameSite::Lax
            } else {
                SameSite::Default
            })
        } else {
            cookie.skipped.push(skip(SkipReason::Unknown));
            continue;
        };
        cookie.attributes.push(attr);
    }
    Ok(cookie)
}

/// §5.6.2 steps 1 to 4: `-`? DIGIT+, as a base-10 integer (saturating).
fn parse_max_age(v: &[u8]) -> Option<i64> {
    let (neg, digits) = match v.first()? {
        b'-' => (true, &v[1..]),
        _ => (false, v),
    };
    if digits.is_empty() || !digits.iter().all(u8::is_ascii_digit) {
        return None;
    }
    let mut n: i64 = 0;
    for &d in digits {
        n = n.saturating_mul(10).saturating_add(i64::from(d - b'0'));
    }
    Some(if neg { n.saturating_neg() } else { n })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn name_value() {
        let c = parse(b"  a b = c d ; Path=/x").unwrap();
        assert_eq!((c.name, c.value), (&b"a b"[..], &b"c d"[..]));
        let c = parse(b"novalue").unwrap();
        assert_eq!((c.name, c.value), (&b""[..], &b"novalue"[..]));
        let c = parse(b"==x=y").unwrap();
        assert_eq!((c.name, c.value), (&b""[..], &b"=x=y"[..]));
        assert_eq!(parse(b"a=b\x7f"), Err(ParseError::Control { at: 3 }));
        assert!(parse(b"a=b\tc").is_ok());
    }

    #[test]
    fn attributes() {
        let c =
            parse(b"a=b; Max-Age=-5; max-age=x; DOMAIN=.Ex.COM; path=rel; Path=/p; SameSite=lax; SameSite=no").unwrap();
        assert_eq!(
            c.attributes,
            alloc::vec![
                Attribute::MaxAge(-5),
                Attribute::Domain(b"ex.com".to_vec()),
                Attribute::Path(None),
                Attribute::Path(Some(b"/p")),
                Attribute::SameSite(SameSite::Lax),
                Attribute::SameSite(SameSite::Default),
            ]
        );
        assert_eq!(c.same_site(), SameSite::Default);
        assert_eq!(c.skipped.len(), 1);
        assert_eq!(parse_max_age(b"99999999999999999999999"), Some(i64::MAX));
        assert_eq!(parse_max_age(b"-"), None);
        assert_eq!(parse_max_age(b"+1"), None);
    }
}
