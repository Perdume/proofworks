//! A cookie store that follows the storage model (RFC 6265bis §5.7) and the
//! retrieval model (§5.8) step by step.
//!
//! It answers two questions exactly as a conforming browser would: is this
//! `Set-Cookie` stored, and if not, which step drops it ([`Rejected`]); and what
//! `Cookie` header (or `document.cookie` string) does a request get.
//!
//! What the caller supplies, because it lives outside the cookie algorithms:
//! the request's host (already a canonical host name: lowercase ASCII; IDNA is
//! the URL parser's job), its path, whether the connection is secure, the
//! same-site context, the current time, and optionally a public-suffix test.

use crate::prefix::{self, Prefix};
use crate::set_cookie::{self, Attribute, ParseError, SameSite};
use crate::text::find_forbidden_ctl;
use alloc::vec::Vec;

/// 400 days, the age limit §5.5 recommends.
pub const DEFAULT_AGE_LIMIT: i64 = 400 * 86_400;

/// Expiry of a cookie with Max-Age <= 0: "the earliest representable date".
pub const EARLIEST: i64 = i64::MIN;
/// Expiry of a session cookie: "the latest representable date".
pub const LATEST: i64 = i64::MAX;

/// Ordering key for creation and last-access times: the clock, then a counter
/// that keeps operations at the same second in order.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Default)]
pub struct Stamp {
    /// Seconds since the Unix epoch.
    pub time: i64,
    /// Operation counter of the jar.
    pub seq: u64,
}

/// A stored cookie: the fields §5.7 lists.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Cookie {
    /// name
    pub name: Vec<u8>,
    /// value
    pub value: Vec<u8>,
    /// expiry-time ([`LATEST`] for session cookies).
    pub expiry: i64,
    /// domain (the request host for host-only cookies).
    pub domain: Vec<u8>,
    /// path
    pub path: Vec<u8>,
    /// creation-time
    pub creation: Stamp,
    /// last-access-time
    pub last_access: Stamp,
    /// persistent-flag
    pub persistent: bool,
    /// host-only-flag
    pub host_only: bool,
    /// secure-only-flag
    pub secure_only: bool,
    /// http-only-flag
    pub http_only: bool,
    /// same-site-flag
    pub same_site: SameSite,
}

/// Which kind of API sets or reads cookies.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Api {
    /// HTTP headers (`Set-Cookie`, `Cookie`).
    Http,
    /// A "non-HTTP" API such as `document.cookie`.
    NonHttp,
}

/// The request-uri side of an operation.
#[derive(Clone, Copy, Debug)]
pub struct Origin<'a> {
    /// Host of the request-uri: a lowercase ASCII host name or an IP address
    /// (IPv6 in brackets), as a URL parser outputs it.
    pub host: &'a [u8],
    /// Path of the request-uri (no query).
    pub path: &'a [u8],
    /// The connection is "secure" (https, or a host the browser trusts).
    pub secure: bool,
}

/// The context a cookie is received in (§5.7 steps 15 and 18).
#[derive(Clone, Copy, Debug)]
pub struct SetContext {
    /// HTTP response or `document.cookie`.
    pub api: Api,
    /// The request (or the document's site for cookies) is same-site.
    pub same_site: bool,
    /// The response belongs to a top-level navigation.
    pub top_level_navigation: bool,
}

impl SetContext {
    /// A same-site HTTP response.
    pub const HTTP: SetContext = SetContext { api: Api::Http, same_site: true, top_level_navigation: false };
    /// `document.cookie` in a same-site document.
    pub const SCRIPT: SetContext = SetContext { api: Api::NonHttp, same_site: true, top_level_navigation: false };
}

/// The context of a retrieval (§5.8.3 step 3).
#[derive(Clone, Copy, Debug)]
pub struct GetContext {
    /// HTTP request or `document.cookie`.
    pub api: Api,
    /// The retrieval's same-site status is "same-site".
    pub same_site: bool,
    /// The request method is "safe".
    pub safe_method: bool,
    /// The request is a top-level navigation.
    pub top_level_navigation: bool,
}

impl GetContext {
    /// A same-site HTTP GET.
    pub const HTTP: GetContext =
        GetContext { api: Api::Http, same_site: true, safe_method: true, top_level_navigation: false };
    /// `document.cookie` in a same-site document.
    pub const SCRIPT: GetContext =
        GetContext { api: Api::NonHttp, same_site: true, safe_method: true, top_level_navigation: false };
}

/// User-agent configuration.
#[derive(Clone, Copy)]
pub struct Policy {
    /// Maximum lifetime in seconds (§5.5).
    pub age_limit: i64,
    /// Returns true for a public suffix such as `com` or `co.uk`. The default
    /// knows none; plug in a Public Suffix List lookup to reject them (§5.7
    /// step 9).
    pub is_public_suffix: fn(&[u8]) -> bool,
}

impl Default for Policy {
    fn default() -> Self {
        Policy { age_limit: DEFAULT_AGE_LIMIT, is_public_suffix: |_| false }
    }
}

impl core::fmt::Debug for Policy {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("Policy").field("age_limit", &self.age_limit).finish_non_exhaustive()
    }
}

/// Why a browser ignores a cookie, with the step of RFC 6265bis that says so.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Rejected {
    /// §5.6: the line has a CTL, or the name and value are too long.
    Parse(ParseError),
    /// §5.7 step 2: empty name and empty value.
    Empty,
    /// §5.7 step 8: the Domain attribute has a non-ASCII octet.
    DomainNotAscii,
    /// §5.7 step 9 / §5.1.2: the request host cannot be canonicalized.
    HostNotCanonical,
    /// §5.7 step 9: the Domain attribute is a public suffix.
    PublicSuffix,
    /// §5.7 step 10: the request host does not domain-match the Domain attribute.
    DomainMismatch,
    /// §5.7 step 13: Secure cookie from a non-secure origin.
    SecureFromInsecure,
    /// §5.7 step 15: HttpOnly cookie from a non-HTTP API.
    HttpOnlyFromScript,
    /// §5.7 step 16: a non-secure cookie would shadow a Secure one.
    ShadowsSecure,
    /// §5.7 step 18: SameSite=Lax/Strict/Default cookie in a cross-site context.
    SameSiteContext,
    /// §5.7 step 19: SameSite=None without Secure.
    SameSiteNoneInsecure,
    /// §5.7 step 20: `__Secure-` name without Secure.
    SecurePrefix,
    /// §5.7 step 21: `__Host-` name without Secure, with a Domain, or without `Path=/`.
    HostPrefix,
    /// §5.7 step 22: nameless cookie whose value starts with `__Secure-` or `__Host-`.
    NamelessPrefix,
    /// §5.7 step 23.2: a non-HTTP API would overwrite an HttpOnly cookie.
    HttpOnlyOverwrite,
}

impl Rejected {
    /// Where the rule is: "§5.7 step 21", and so on.
    pub fn section(&self) -> &'static str {
        match self {
            Rejected::Parse(ParseError::Control { .. }) => "§5.6 step 1",
            Rejected::Parse(ParseError::TooLong { .. }) => "§5.6 step 5",
            Rejected::Empty => "§5.7 step 2",
            Rejected::DomainNotAscii => "§5.7 step 8",
            Rejected::HostNotCanonical => "§5.7 step 9.2",
            Rejected::PublicSuffix => "§5.7 step 9.3",
            Rejected::DomainMismatch => "§5.7 step 10",
            Rejected::SecureFromInsecure => "§5.7 step 13",
            Rejected::HttpOnlyFromScript => "§5.7 step 15",
            Rejected::ShadowsSecure => "§5.7 step 16",
            Rejected::SameSiteContext => "§5.7 step 18",
            Rejected::SameSiteNoneInsecure => "§5.7 step 19",
            Rejected::SecurePrefix => "§5.7 step 20",
            Rejected::HostPrefix => "§5.7 step 21",
            Rejected::NamelessPrefix => "§5.7 step 22",
            Rejected::HttpOnlyOverwrite => "§5.7 step 23.2",
        }
    }

    /// One-line explanation.
    pub fn reason(&self) -> &'static str {
        match self {
            Rejected::Parse(ParseError::Control { .. }) => "the line contains a control character other than HTAB",
            Rejected::Parse(ParseError::TooLong { .. }) => "name and value together exceed 4096 octets",
            Rejected::Empty => "both the name and the value are empty",
            Rejected::DomainNotAscii => "the Domain attribute contains a non-ASCII octet",
            Rejected::HostNotCanonical => "the request host is not a canonical host name",
            Rejected::PublicSuffix => "the Domain attribute is a public suffix",
            Rejected::DomainMismatch => "the request host does not domain-match the Domain attribute",
            Rejected::SecureFromInsecure => "a Secure cookie cannot be set from a non-secure origin",
            Rejected::HttpOnlyFromScript => "an HttpOnly cookie cannot be set from a non-HTTP API",
            Rejected::ShadowsSecure => "a non-secure cookie cannot overlay an existing Secure cookie",
            Rejected::SameSiteContext => "a SameSite=Lax/Strict cookie cannot be set in this cross-site context",
            Rejected::SameSiteNoneInsecure => "SameSite=None requires the Secure attribute",
            Rejected::SecurePrefix => "a __Secure- cookie requires the Secure attribute",
            Rejected::HostPrefix => "a __Host- cookie requires Secure, Path=/ and no Domain attribute",
            Rejected::NamelessPrefix => "a nameless cookie cannot have a value that starts with __Secure- or __Host-",
            Rejected::HttpOnlyOverwrite => "a non-HTTP API cannot overwrite an HttpOnly cookie",
        }
    }
}

/// What happened to a cookie that passed every check.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stored {
    /// A new cookie.
    New,
    /// It replaced a cookie with the same name, domain, host-only-flag and path.
    Replaced,
    /// It was stored already expired (a deletion): any old cookie is gone and
    /// so is the new one.
    Expired,
}

/// The cookie store.
#[derive(Clone, Debug, Default)]
pub struct Jar {
    cookies: Vec<Cookie>,
    seq: u64,
    policy: Policy,
}

/// A host is "canonicalized" here when it is non-empty ASCII without upper case.
fn canonical_host(host: &[u8]) -> Option<&[u8]> {
    (!host.is_empty() && host.iter().all(|&b| b.is_ascii() && !b.is_ascii_uppercase())).then_some(host)
}

/// An IP address rather than a host name: an IPv6 literal, or a name whose last
/// label is numeric (what a URL parser would have turned into IPv4).
pub fn is_ip_address(host: &[u8]) -> bool {
    if host.first() == Some(&b'[') || host.contains(&b':') {
        return true;
    }
    let last = host.rsplit(|&b| b == b'.').find(|l| !l.is_empty()).unwrap_or(b"");
    !last.is_empty()
        && (last.iter().all(u8::is_ascii_digit) || (last.len() > 1 && last[..2].eq_ignore_ascii_case(b"0x")))
}

/// Domain matching (§5.1.3): `string` domain-matches `domain`.
pub fn domain_match(string: &[u8], domain: &[u8]) -> bool {
    if string == domain {
        return true;
    }
    !domain.is_empty()
        && string.len() > domain.len()
        && string.ends_with(domain)
        && string[string.len() - domain.len() - 1] == b'.'
        && !is_ip_address(string)
}

/// The default-path of a request-uri path (§5.1.4).
pub fn default_path(uri_path: &[u8]) -> &[u8] {
    if uri_path.first() != Some(&b'/') {
        return b"/";
    }
    match uri_path.iter().rposition(|&b| b == b'/') {
        Some(0) | None => b"/",
        Some(i) => &uri_path[..i],
    }
}

/// Path-match (§5.1.4): `request_path` path-matches `cookie_path`.
pub fn path_match(request_path: &[u8], cookie_path: &[u8]) -> bool {
    request_path == cookie_path
        || (request_path.starts_with(cookie_path)
            && (cookie_path.last() == Some(&b'/') || request_path[cookie_path.len()] == b'/'))
}

impl Jar {
    /// An empty jar with the default policy.
    pub fn new() -> Jar {
        Jar::default()
    }

    /// An empty jar with `policy`.
    pub fn with_policy(policy: Policy) -> Jar {
        Jar { policy, ..Jar::default() }
    }

    /// The stored cookies, in insertion order.
    pub fn cookies(&self) -> &[Cookie] {
        &self.cookies
    }

    /// Remove every cookie.
    pub fn clear(&mut self) {
        self.cookies.clear();
    }

    /// "The current session is over": remove non-persistent cookies.
    pub fn end_session(&mut self) {
        self.cookies.retain(|c| c.persistent);
    }

    /// Evict cookies whose expiry date is in the past.
    pub fn evict_expired(&mut self, now: i64) {
        self.cookies.retain(|c| c.expiry >= now);
    }

    fn stamp(&mut self, now: i64) -> Stamp {
        self.seq += 1;
        Stamp { time: now, seq: self.seq }
    }

    /// Receive a `Set-Cookie` field value (or a `document.cookie` assignment)
    /// from `origin` at time `now`: §5.6, then §5.7.
    pub fn set(&mut self, line: &[u8], origin: &Origin<'_>, ctx: &SetContext, now: i64) -> Result<Stored, Rejected> {
        let parsed = set_cookie::parse(line).map_err(Rejected::Parse)?;
        let cookie = self.check(&parsed, origin, ctx, now)?;
        self.evict_expired(now);
        Ok(self.insert(cookie, ctx, now)?)
    }

    /// §5.7 steps 2 to 22 for a parsed cookie: the cookie that would be stored,
    /// before replacement (steps 23 and 24). Does not change the jar.
    pub fn check(
        &self,
        c: &set_cookie::SetCookie<'_>,
        origin: &Origin<'_>,
        ctx: &SetContext,
        now: i64,
    ) -> Result<Cookie, Rejected> {
        // Step 2.
        if c.name.is_empty() && c.value.is_empty() {
            return Err(Rejected::Empty);
        }
        // Steps 3 and 4 repeat §5.6 steps 1 and 5 for cookies from other APIs.
        if let Some(at) = find_forbidden_ctl(c.name).or_else(|| find_forbidden_ctl(c.value)) {
            return Err(Rejected::Parse(ParseError::Control { at }));
        }
        if c.name.len() + c.value.len() > set_cookie::MAX_NAME_VALUE {
            return Err(Rejected::Parse(ParseError::TooLong { len: c.name.len() + c.value.len() }));
        }
        // Step 6: Max-Age wins over Expires; the last one of each counts.
        let age_limit = self.policy.age_limit;
        let max_age = c.last(|a| match a {
            Attribute::MaxAge(n) => Some(*n),
            _ => None,
        });
        let expires = c.last(|a| match a {
            Attribute::Expires(d) => Some(d.unix()),
            _ => None,
        });
        let (persistent, expiry) = match (max_age, expires) {
            (Some(delta), _) => {
                let delta = delta.min(age_limit);
                (true, if delta <= 0 { EARLIEST } else { now.saturating_add(delta) })
            }
            (None, Some(t)) => (true, t.min(now.saturating_add(age_limit))),
            (None, None) => (false, LATEST),
        };
        // Step 7.
        let mut domain_attr: &[u8] = c.domain().unwrap_or(b"");
        // Step 8: CHAR is %x01-7F.
        if domain_attr.iter().any(|&b| b >= 0x80) {
            return Err(Rejected::DomainNotAscii);
        }
        // Step 9.
        let host = canonical_host(origin.host);
        if !domain_attr.is_empty() && (self.policy.is_public_suffix)(domain_attr) {
            let host = host.ok_or(Rejected::HostNotCanonical)?;
            if domain_attr == host {
                domain_attr = b"";
            } else {
                return Err(Rejected::PublicSuffix);
            }
        }
        let host = host.ok_or(Rejected::HostNotCanonical)?;
        // Step 10.
        let (host_only, domain) = if !domain_attr.is_empty() {
            if !domain_match(host, domain_attr) {
                return Err(Rejected::DomainMismatch);
            }
            (false, domain_attr)
        } else {
            (true, host)
        };
        // Step 11.
        let path_attr = c.path();
        let path = match path_attr {
            Some(Some(p)) => p,
            _ => default_path(origin.path),
        };
        // Steps 12 and 13.
        let secure_only = c.secure();
        if secure_only && !origin.secure {
            return Err(Rejected::SecureFromInsecure);
        }
        // Steps 14 and 15.
        let http_only = c.http_only();
        if http_only && ctx.api == Api::NonHttp {
            return Err(Rejected::HttpOnlyFromScript);
        }
        // Step 16.
        if !secure_only && !origin.secure {
            let shadows = self.cookies.iter().any(|old| {
                old.name == c.name
                    && old.secure_only
                    && (domain_match(&old.domain, domain) || domain_match(domain, &old.domain))
                    && path_match(path, &old.path)
            });
            if shadows {
                return Err(Rejected::ShadowsSecure);
            }
        }
        // Step 17.
        let same_site = c.same_site();
        // Step 18.
        if same_site != SameSite::None {
            if ctx.api == Api::NonHttp && !ctx.same_site {
                return Err(Rejected::SameSiteContext);
            }
            if !ctx.same_site && !ctx.top_level_navigation {
                return Err(Rejected::SameSiteContext);
            }
        }
        // Step 19.
        if same_site == SameSite::None && !secure_only {
            return Err(Rejected::SameSiteNoneInsecure);
        }
        // Steps 20 and 21.
        match Prefix::of_ci(c.name) {
            Some(Prefix::Secure) if !secure_only => return Err(Rejected::SecurePrefix),
            Some(Prefix::Host) if !(secure_only && host_only && path_attr.is_some() && path == b"/") => {
                return Err(Rejected::HostPrefix);
            }
            _ => {}
        }
        // Step 22.
        if c.name.is_empty() && prefix::Prefix::of_ci(c.value).is_some() {
            return Err(Rejected::NamelessPrefix);
        }
        let stamp = Stamp { time: now, seq: 0 };
        Ok(Cookie {
            name: c.name.to_vec(),
            value: c.value.to_vec(),
            expiry,
            domain: domain.to_vec(),
            path: path.to_vec(),
            creation: stamp,
            last_access: stamp,
            persistent,
            host_only,
            secure_only,
            http_only,
            same_site,
        })
    }

    /// Steps 23 and 24, then eviction of what expired.
    fn insert(&mut self, mut cookie: Cookie, ctx: &SetContext, now: i64) -> Result<Stored, Rejected> {
        let stamp = self.stamp(now);
        cookie.creation = stamp;
        cookie.last_access = stamp;
        let old = self.cookies.iter().position(|o| {
            o.name == cookie.name
                && o.domain == cookie.domain
                && o.host_only == cookie.host_only
                && o.path == cookie.path
        });
        let mut outcome = Stored::New;
        if let Some(i) = old {
            if ctx.api == Api::NonHttp && self.cookies[i].http_only {
                return Err(Rejected::HttpOnlyOverwrite);
            }
            cookie.creation = self.cookies[i].creation;
            self.cookies.remove(i);
            outcome = Stored::Replaced;
        }
        let expired = cookie.expiry < now;
        self.cookies.push(cookie);
        self.evict_expired(now);
        Ok(if expired { Stored::Expired } else { outcome })
    }

    /// The cookies a retrieval gets (§5.8.3 steps 1 to 5), in the order of
    /// step 4. Updates their last-access-time.
    pub fn retrieve(&mut self, origin: &Origin<'_>, ctx: &GetContext, now: i64) -> Vec<&Cookie> {
        self.evict_expired(now);
        let Some(host) = canonical_host(origin.host) else {
            return Vec::new();
        };
        let ps = self.policy.is_public_suffix;
        let mut idx: Vec<usize> = (0..self.cookies.len())
            .filter(|&i| {
                let c = &self.cookies[i];
                let domain_ok =
                    if c.host_only { host == c.domain } else { domain_match(host, &c.domain) && !ps(&c.domain) };
                let path = if origin.path.is_empty() { &b"/"[..] } else { origin.path };
                domain_ok
                    && path_match(path, &c.path)
                    && (!c.secure_only || origin.secure)
                    && !(c.http_only && ctx.api == Api::NonHttp)
                    && (c.same_site == SameSite::None
                        || ctx.same_site
                        || (ctx.api == Api::Http
                            && matches!(c.same_site, SameSite::Lax | SameSite::Default)
                            && ctx.safe_method
                            && ctx.top_level_navigation))
            })
            .collect();
        idx.sort_by(|&a, &b| {
            let (a, b) = (&self.cookies[a], &self.cookies[b]);
            b.path.len().cmp(&a.path.len()).then(a.creation.cmp(&b.creation))
        });
        let stamp = self.stamp(now);
        for &i in &idx {
            self.cookies[i].last_access = stamp;
        }
        idx.into_iter().map(|i| &self.cookies[i]).collect()
    }

    /// The cookie-string a retrieval produces (§5.8.3 step 6): what goes in the
    /// `Cookie` header, or what `document.cookie` returns.
    pub fn cookie_string(&mut self, origin: &Origin<'_>, ctx: &GetContext, now: i64) -> Vec<u8> {
        serialize(self.retrieve(origin, ctx, now).into_iter().map(|c| (&c.name[..], &c.value[..])))
    }
}

/// §5.8.3 step 6: `name=value` (or just `value` when the name is empty),
/// joined with `"; "`.
pub fn serialize<'a>(cookies: impl IntoIterator<Item = (&'a [u8], &'a [u8])>) -> Vec<u8> {
    let mut out = Vec::new();
    for (i, (name, value)) in cookies.into_iter().enumerate() {
        if i > 0 {
            out.extend_from_slice(b"; ");
        }
        if !name.is_empty() {
            out.extend_from_slice(name);
            out.push(b'=');
        }
        out.extend_from_slice(value);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOW: i64 = 1_765_238_400;

    #[test]
    fn helpers() {
        assert_eq!(default_path(b""), b"/");
        assert_eq!(default_path(b"/"), b"/");
        assert_eq!(default_path(b"/a"), b"/");
        assert_eq!(default_path(b"/a/b"), b"/a");
        assert_eq!(default_path(b"/a/b/"), b"/a/b");
        assert!(path_match(b"/a/b", b"/a"));
        assert!(path_match(b"/a/", b"/a/"));
        assert!(!path_match(b"/ab", b"/a"));
        assert!(domain_match(b"www.ex.com", b"ex.com"));
        assert!(!domain_match(b"wwwex.com", b"ex.com"));
        assert!(!domain_match(b"1.2.3.4", b"2.3.4"));
    }

    #[test]
    fn host_prefix() {
        let o = Origin { host: b"site.example", path: b"/", secure: true };
        let mut j = Jar::new();
        let s = |j: &mut Jar, l: &str| j.set(l.as_bytes(), &o, &SetContext::HTTP, NOW);
        assert_eq!(s(&mut j, "__Host-SID=1; Secure; Path=/"), Ok(Stored::New));
        assert_eq!(s(&mut j, "__Host-SID=1; Secure; Domain=site.example; Path=/"), Err(Rejected::HostPrefix));
        assert_eq!(s(&mut j, "__HOST-SID=1; Secure"), Err(Rejected::HostPrefix));
        assert_eq!(s(&mut j, "__secure-x=1"), Err(Rejected::SecurePrefix));
        assert_eq!(s(&mut j, "=__Host-SID=evil"), Err(Rejected::NamelessPrefix));
        assert_eq!(j.cookie_string(&o, &GetContext::HTTP, NOW), b"__Host-SID=1");
    }
}
