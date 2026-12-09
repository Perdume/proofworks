//! Writing `Set-Cookie` headers that follow the server grammar of RFC 6265bis
//! §4.1.1 and that a conforming browser will not reject for their prefix.
//!
//! ```
//! use cookieguard::build::SetCookieBuilder;
//! use cookieguard::set_cookie::SameSite;
//!
//! let h = SetCookieBuilder::new("__Host-sid", "abc123")
//!     .secure()
//!     .path("/")
//!     .http_only()
//!     .same_site(SameSite::Lax)
//!     .max_age(3600)
//!     .build()
//!     .unwrap();
//! assert_eq!(h, "__Host-sid=abc123; Path=/; Max-Age=3600; Secure; HttpOnly; SameSite=Lax");
//!
//! // A __Host- cookie with a Domain is rejected by every conforming browser.
//! assert!(SetCookieBuilder::new("__Host-sid", "x").secure().path("/").domain("example.com").build().is_err());
//! ```

use crate::prefix::{Prefix, Violation};
use crate::set_cookie::{MAX_ATTRIBUTE_VALUE, MAX_NAME_VALUE, SameSite};
use crate::text::{is_av_octet, is_cookie_octet, is_tchar};
use alloc::string::String;

/// Why a cookie cannot be written.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BuildError {
    /// The name is empty or not an RFC 9110 token.
    Name,
    /// The value has a byte outside cookie-octet (`%x21 / %x23-2B / %x2D-3A /
    /// %x3C-5B / %x5D-7E`): space, `"`, `,`, `;`, `\`, a CTL or non-ASCII.
    /// Encode the value first (for example as base64url).
    Value {
        /// Offset of the byte.
        at: usize,
    },
    /// Name and value together exceed 4096 octets.
    TooLong,
    /// The Domain is not a host name (letters, digits, hyphens, dots; labels of
    /// 1 to 63 octets).
    Domain,
    /// The Path does not start with `/`, or has a CTL or `;`.
    Path,
    /// An attribute value exceeds 1024 octets.
    AttributeTooLong,
    /// Max-Age must be at least 1 (`non-zero-digit *DIGIT`); use
    /// [`SetCookieBuilder::delete`] to remove a cookie.
    MaxAge,
    /// Expires is outside the years 1601 to 9999.
    Expires,
    /// The prefix rules would make browsers reject the cookie.
    Prefix(Violation),
    /// The name starts with `__Secure-` or `__Host-` in another case.
    /// Browsers apply the prefix anyway; servers that compare names
    /// case-insensitively get confused (§5.4).
    PrefixCase,
    /// SameSite=None without Secure is rejected by browsers (§5.7 step 19).
    SameSiteNone,
}

/// A `Set-Cookie` value under construction.
#[derive(Clone, Debug)]
pub struct SetCookieBuilder<'a> {
    name: &'a str,
    value: &'a str,
    quoted: bool,
    domain: Option<&'a str>,
    path: Option<&'a str>,
    max_age: Option<u64>,
    expires: Option<i64>,
    secure: bool,
    http_only: bool,
    same_site: Option<SameSite>,
    partitioned: bool,
}

impl<'a> SetCookieBuilder<'a> {
    /// A cookie named `name` with value `value`.
    pub fn new(name: &'a str, value: &'a str) -> Self {
        SetCookieBuilder {
            name,
            value,
            quoted: false,
            domain: None,
            path: None,
            max_age: None,
            expires: None,
            secure: false,
            http_only: false,
            same_site: None,
            partitioned: false,
        }
    }

    /// Send the value in double quotes. Browsers keep the quotes as part of the
    /// value; this only exists for applications that expect them.
    pub fn quoted(mut self) -> Self {
        self.quoted = true;
        self
    }

    /// `Domain=`: send the cookie to `domain` and its subdomains too.
    pub fn domain(mut self, domain: &'a str) -> Self {
        self.domain = Some(domain);
        self
    }

    /// `Path=`.
    pub fn path(mut self, path: &'a str) -> Self {
        self.path = Some(path);
        self
    }

    /// `Max-Age=` in seconds (at least 1). Browsers cap it at 400 days.
    pub fn max_age(mut self, seconds: u64) -> Self {
        self.max_age = Some(seconds);
        self
    }

    /// `Expires=` as seconds since the Unix epoch.
    pub fn expires(mut self, unix: i64) -> Self {
        self.expires = Some(unix);
        self
    }

    /// Remove the cookie: `Expires=Thu, 01 Jan 1970 00:00:00 GMT`. The other
    /// attributes must match the cookie being removed (name, Domain, Path).
    pub fn delete(mut self) -> Self {
        self.max_age = None;
        self.expires = Some(0);
        self
    }

    /// `Secure`.
    pub fn secure(mut self) -> Self {
        self.secure = true;
        self
    }

    /// `HttpOnly`.
    pub fn http_only(mut self) -> Self {
        self.http_only = true;
        self
    }

    /// `SameSite=`. [`SameSite::Default`] writes no attribute.
    pub fn same_site(mut self, s: SameSite) -> Self {
        self.same_site = Some(s);
        self
    }

    /// `Partitioned` (CHIPS; an extension-av for RFC 6265bis).
    pub fn partitioned(mut self) -> Self {
        self.partitioned = true;
        self
    }

    /// The `Set-Cookie` field value.
    pub fn build(&self) -> Result<String, BuildError> {
        let name = self.name.as_bytes();
        let value = self.value.as_bytes();
        if name.is_empty() || !name.iter().all(|&b| is_tchar(b)) {
            return Err(BuildError::Name);
        }
        if let Some(at) = value.iter().position(|&b| !is_cookie_octet(b)) {
            return Err(BuildError::Value { at });
        }
        if name.len() + value.len() + if self.quoted { 2 } else { 0 } > MAX_NAME_VALUE {
            return Err(BuildError::TooLong);
        }
        if let Some(d) = self.domain {
            if d.len() > MAX_ATTRIBUTE_VALUE || !is_subdomain(d.as_bytes()) {
                return Err(if d.len() > MAX_ATTRIBUTE_VALUE {
                    BuildError::AttributeTooLong
                } else {
                    BuildError::Domain
                });
            }
        }
        if let Some(p) = self.path {
            let p = p.as_bytes();
            if p.len() > MAX_ATTRIBUTE_VALUE {
                return Err(BuildError::AttributeTooLong);
            }
            if p.first() != Some(&b'/') || !p.iter().all(|&b| is_av_octet(b)) {
                return Err(BuildError::Path);
            }
        }
        if self.max_age == Some(0) {
            return Err(BuildError::MaxAge);
        }
        let expires = match self.expires {
            Some(t) => Some(crate::date::imf_fixdate(t).ok_or(BuildError::Expires)?),
            None => None,
        };
        // Prefixes: browsers match them case-insensitively (§5.4).
        match Prefix::of_ci(name) {
            Some(p) if Prefix::of_exact(name) != Some(p) => return Err(BuildError::PrefixCase),
            Some(Prefix::Secure) if !self.secure => return Err(BuildError::Prefix(Violation::SecureWithoutSecure)),
            Some(Prefix::Host) => {
                if !self.secure {
                    return Err(BuildError::Prefix(Violation::HostWithoutSecure));
                }
                if self.domain.is_some() {
                    return Err(BuildError::Prefix(Violation::HostWithDomain));
                }
                if self.path != Some("/") {
                    return Err(BuildError::Prefix(Violation::HostPathNotRoot));
                }
            }
            _ => {}
        }
        if self.same_site == Some(SameSite::None) && !self.secure {
            return Err(BuildError::SameSiteNone);
        }
        let mut s = String::with_capacity(name.len() + value.len() + 64);
        s.push_str(self.name);
        s.push('=');
        if self.quoted {
            s.push('"');
        }
        s.push_str(self.value);
        if self.quoted {
            s.push('"');
        }
        if let Some(p) = self.path {
            s.push_str("; Path=");
            s.push_str(p);
        }
        if let Some(d) = self.domain {
            s.push_str("; Domain=");
            s.push_str(d);
        }
        if let Some(n) = self.max_age {
            s.push_str("; Max-Age=");
            push_u64(&mut s, n);
        }
        if let Some(e) = expires {
            s.push_str("; Expires=");
            s.push_str(&e);
        }
        if self.secure {
            s.push_str("; Secure");
        }
        if self.http_only {
            s.push_str("; HttpOnly");
        }
        match self.same_site {
            Some(SameSite::None) => s.push_str("; SameSite=None"),
            Some(SameSite::Lax) => s.push_str("; SameSite=Lax"),
            Some(SameSite::Strict) => s.push_str("; SameSite=Strict"),
            Some(SameSite::Default) | None => {}
        }
        if self.partitioned {
            s.push_str("; Partitioned");
        }
        Ok(s)
    }
}

fn push_u64(s: &mut String, mut n: u64) {
    let mut buf = [0u8; 20];
    let mut i = buf.len();
    loop {
        i -= 1;
        buf[i] = b'0' + (n % 10) as u8;
        n /= 10;
        if n == 0 {
            break;
        }
    }
    for &b in &buf[i..] {
        s.push(char::from(b));
    }
}

/// `<subdomain>` of RFC 1034 §3.5 with RFC 1123 §2.1: dot-separated labels of
/// letters, digits and hyphens, 1 to 63 octets, not starting or ending with a
/// hyphen; 253 octets at most.
pub fn is_subdomain(d: &[u8]) -> bool {
    !d.is_empty()
        && d.len() <= 253
        && d.split(|&b| b == b'.').all(|l| {
            !l.is_empty()
                && l.len() <= 63
                && l.iter().all(|&b| b.is_ascii_alphanumeric() || b == b'-')
                && l[0] != b'-'
                && l[l.len() - 1] != b'-'
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rules() {
        let b = SetCookieBuilder::new;
        assert_eq!(b("a", "b").build().unwrap(), "a=b");
        assert_eq!(b("a", "b c").build(), Err(BuildError::Value { at: 1 }));
        assert_eq!(b("a b", "c").build(), Err(BuildError::Name));
        assert_eq!(b("", "c").build(), Err(BuildError::Name));
        assert_eq!(b("__secure-x", "1").secure().build(), Err(BuildError::PrefixCase));
        assert_eq!(b("__Secure-x", "1").build(), Err(BuildError::Prefix(Violation::SecureWithoutSecure)));
        assert_eq!(b("__Host-x", "1").secure().build(), Err(BuildError::Prefix(Violation::HostPathNotRoot)));
        assert_eq!(b("a", "1").same_site(SameSite::None).build(), Err(BuildError::SameSiteNone));
        assert_eq!(b("a", "1").max_age(0).build(), Err(BuildError::MaxAge));
        assert_eq!(b("a", "1").path("x").build(), Err(BuildError::Path));
        assert_eq!(b("a", "1").domain(".ex.com").build(), Err(BuildError::Domain));
        assert_eq!(b("a", "").delete().path("/").build().unwrap(), "a=; Path=/; Expires=Thu, 01 Jan 1970 00:00:00 GMT");
    }
}
