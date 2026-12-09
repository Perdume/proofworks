//! Matching a URL against a source list.
//!
//! Chromium has two implementations, and which one runs depends on the check:
//!
//! - [`Matcher::Renderer`] (Blink, `csp_source.cc` and `source_list_directive.cc`)
//!   decides subresources, workers, inline code, eval, `base-uri` and
//!   `form-action`.
//! - [`Matcher::Browser`] (the network service, `csp_source.cc` and
//!   `csp_source_list.cc` under `services/network`) decides frame navigations
//!   (`frame-src`, `fenced-frame-src`, their `child-src`/`default-src`
//!   fallbacks) and `frame-ancestors`.
//!
//! They differ in the port and `'self'` rules when an `http:` expression meets
//! an `https:` URL, and in whether `*` matches `ws:`/`wss:` (both allow it
//! today; Chromium counts the cases it would block). Both differ from CSP3 in
//! places the crate documents in `SPEC.md`.
use alloc::string::String;

use crate::source::{HostPattern, HostSource, PortPattern, SourceList};
use crate::url::{Url, decode_path, default_port};

/// Which of Chromium's two matchers to run.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Matcher {
    /// Blink, in the renderer.
    Renderer,
    /// The network service, in the browser process.
    Browser,
}

/// The origin `'self'` and schemeless sources are resolved against: scheme,
/// host and effective port of the protected document (Chromium's
/// `ComputeSelfOrigin`). `file:` documents get an empty host.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SelfOrigin {
    /// Scheme, empty for an opaque origin.
    pub scheme: String,
    /// Host, empty for schemes without one.
    pub host: String,
    /// The port or the scheme's default port.
    pub port: Option<u16>,
}

impl SelfOrigin {
    /// The self-origin of a document at `url`.
    pub fn of(url: &Url) -> SelfOrigin {
        if url.scheme() == "file" {
            return SelfOrigin { scheme: "file".into(), host: String::new(), port: None };
        }
        SelfOrigin {
            scheme: url.scheme().into(),
            host: url.host().unwrap_or("").into(),
            port: url.effective_port(),
        }
    }

    /// An opaque origin (sandboxed document): `'self'` and schemeless
    /// sources match nothing.
    pub fn opaque() -> SelfOrigin {
        SelfOrigin { scheme: String::new(), host: String::new(), port: None }
    }

    fn as_source(&self) -> HostSource {
        HostSource {
            text: String::new(),
            scheme: if self.scheme.is_empty() { None } else { Some(self.scheme.clone()) },
            host: Some(HostPattern { wildcard: false, name: self.host.clone() }),
            port: match self.port {
                Some(p) => PortPattern::Number(p as u32),
                None => PortPattern::Unspecified,
            },
            path: None,
        }
    }
}

/// What in a source list matched a URL.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Match {
    /// `*`.
    Star,
    /// `'self'`.
    SelfKeyword,
    /// The source expression with this index in [`SourceList::sources`].
    Source(usize),
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum SchemeMatch {
    No,
    Upgrade,
    Exact,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum PortMatch {
    No,
    Wildcard,
    Upgrade,
    Exact,
}

fn is_http_family(s: &str) -> bool {
    s == "http" || s == "https"
}

fn is_default_port_for(port: u32, protocol: &str) -> bool {
    match port {
        80 => protocol == "http" || protocol == "ws",
        443 => protocol == "https" || protocol == "wss",
        21 => protocol == "ftp",
        _ => false,
    }
}

/// The host CSP compares: Chromium gives non-standard URLs an empty host.
fn url_host(url: &Url) -> &str {
    url.host().unwrap_or("")
}

fn host_matches(p: &HostPattern, host: &str) -> bool {
    if p.wildcard {
        if p.name.is_empty() {
            return true;
        }
        host.len() > p.name.len() && host.ends_with(p.name.as_str()) && host.as_bytes()[host.len() - p.name.len() - 1] == b'.'
    } else {
        p.name == host
    }
}

fn path_matches(src: &HostSource, url: &Url) -> bool {
    let Some(sp) = src.path.as_deref() else { return true };
    if sp.is_empty() || (sp == "/" && url.path().is_empty()) {
        return true;
    }
    let path = decode_path(url.path());
    if sp.ends_with('/') { path.starts_with(sp) } else { path == sp }
}

fn scheme_match(allowed: &str, protocol: &str) -> SchemeMatch {
    if allowed == protocol {
        SchemeMatch::Exact
    } else if (allowed == "http" && protocol == "https") || (allowed == "ws" && protocol == "wss") {
        SchemeMatch::Upgrade
    } else {
        SchemeMatch::No
    }
}

// ---- Blink -----------------------------------------------------------------

fn blink_scheme(src: &HostSource, protocol: &str, self_protocol: &str) -> SchemeMatch {
    scheme_match(src.scheme.as_deref().unwrap_or(self_protocol), protocol)
}

/// Blink's `PortMatches`. `port` is the URL's explicit (non-default) port.
fn blink_port(src: &HostSource, self_protocol: &str, port: Option<u16>, protocol: &str) -> PortMatch {
    let sp = match src.port {
        PortPattern::Any => return PortMatch::Wildcard,
        PortPattern::Number(n) => Some(n),
        PortPattern::Unspecified => None,
    };
    let up = port.map(u32::from);
    if sp == up {
        return if up.is_none() { PortMatch::Wildcard } else { PortMatch::Exact };
    }
    let is_scheme_http = src.scheme.as_deref().unwrap_or(self_protocol) == "http";
    if (sp == Some(80) || ((sp.is_none() || sp == Some(443)) && is_scheme_http))
        && (up == Some(443) || (up.is_none() && default_port(protocol) == Some(443)))
    {
        return PortMatch::Upgrade;
    }
    match (up, sp) {
        // Chromium passes the int port to a uint16_t parameter here, so a
        // source port of 65616 (65536 + 80) counts as http's default.
        (None, Some(s)) if is_default_port_for(u32::from(s as u16), protocol) => PortMatch::Exact,
        (Some(u), None) if is_default_port_for(u, protocol) => PortMatch::Exact,
        _ => PortMatch::No,
    }
}

fn blink_source_matches(src: &HostSource, self_protocol: &str, url: &Url, redirected: bool) -> bool {
    let sm = blink_scheme(src, url.scheme(), self_protocol);
    if sm == SchemeMatch::No {
        return false;
    }
    let Some(host) = &src.host else { return true };
    let paths = redirected || path_matches(src, url);
    let pm = blink_port(src, self_protocol, url.port(), url.scheme());
    let needs_upgrade = sm == SchemeMatch::Upgrade || pm == PortMatch::Upgrade;
    let can_upgrade = sm == SchemeMatch::Upgrade && matches!(pm, PortMatch::Upgrade | PortMatch::Wildcard);
    if needs_upgrade && !can_upgrade {
        return false;
    }
    host_matches(host, url_host(url)) && pm != PortMatch::No && paths
}

/// Blink's `CSPSourceMatchesAsSelf`.
fn blink_matches_self(me: &SelfOrigin, url: &Url) -> bool {
    let src = me.as_source();
    let protocol = url.scheme();
    let sm = blink_scheme(&src, protocol, &me.scheme);
    if protocol == "file" && sm == SchemeMatch::Exact {
        return true;
    }
    let hosts = host_matches(src.host.as_ref().unwrap(), url_host(url));
    let pm = blink_port(&src, &me.scheme, url.port(), protocol);
    if sm == SchemeMatch::Exact && hosts && matches!(pm, PortMatch::Exact | PortMatch::Wildcard) {
        return true;
    }
    let self_port_default = match me.port {
        None => true,
        Some(p) => is_default_port_for(p as u32, &me.scheme),
    };
    let url_port_default = match url.port() {
        None => true,
        Some(p) => is_default_port_for(p as u32, protocol),
    };
    let ports = pm == PortMatch::Exact || (self_port_default && url_port_default);
    hosts && ports && (protocol == "https" || protocol == "wss" || me.scheme == "http")
}

fn blink_list(list: &SourceList, me: &SelfOrigin, url: &Url, redirected: bool) -> Option<Match> {
    let protocol = url.scheme();
    if list.allow_star && (is_http_family(protocol) || (!protocol.is_empty() && protocol == me.scheme)) {
        return Some(Match::Star);
    }
    if list.allow_self && blink_matches_self(me, url) {
        return Some(Match::SelfKeyword);
    }
    if let Some(i) = list.sources.iter().position(|s| blink_source_matches(s, &me.scheme, url, redirected)) {
        return Some(Match::Source(i));
    }
    if list.allow_star && (protocol == "ws" || protocol == "wss") {
        return Some(Match::Star);
    }
    None
}

// ---- network service --------------------------------------------------------

fn net_scheme(src: &HostSource, me: &SelfOrigin, protocol: &str) -> SchemeMatch {
    let allowed = match src.scheme.as_deref() {
        Some(s) => s,
        None if me.scheme.is_empty() => return SchemeMatch::No,
        None => me.scheme.as_str(),
    };
    scheme_match(allowed, protocol)
}

fn dport(scheme: &str) -> i64 {
    default_port(scheme).map_or(-1, i64::from)
}

/// The network service's `SourceAllowPort`. `port` is the URL's effective
/// port, -1 when the scheme has none.
fn net_port(src: &HostSource, port: i64, scheme: &str) -> PortMatch {
    let sp: i64 = match src.port {
        PortPattern::Any => return PortMatch::Wildcard,
        PortPattern::Number(n) => i64::from(n),
        PortPattern::Unspecified => -1,
    };
    if sp == port {
        return if sp == -1 { PortMatch::Wildcard } else { PortMatch::Exact };
    }
    if sp == -1 && dport(scheme) == port {
        return PortMatch::Wildcard;
    }
    if port == -1 && sp == dport(scheme) {
        return PortMatch::Wildcard;
    }
    let source_port = if sp == -1 { dport(src.scheme.as_deref().unwrap_or("")) } else { sp };
    let port = if port == -1 { dport(scheme) } else { port };
    if source_port == 80 && port == 443 { PortMatch::Upgrade } else { PortMatch::No }
}

fn net_source_matches(src: &HostSource, me: &SelfOrigin, url: &Url, redirected: bool) -> bool {
    let protocol = url.scheme();
    let Some(host) = &src.host else { return net_scheme(src, me, protocol) != SchemeMatch::No };
    let port = url.effective_port().map_or(-1, i64::from);
    let pm = net_port(src, port, protocol);
    let sm = net_scheme(src, me, protocol);
    if sm == SchemeMatch::Upgrade && !matches!(pm, PortMatch::Upgrade | PortMatch::Wildcard) {
        return false;
    }
    if pm == PortMatch::Upgrade && sm != SchemeMatch::Upgrade {
        return false;
    }
    sm != SchemeMatch::No
        && host_matches(host, url_host(url))
        && pm != PortMatch::No
        && (redirected || path_matches(src, url))
}

fn net_list(list: &SourceList, me: &SelfOrigin, url: &Url, redirected: bool) -> Option<Match> {
    let protocol = url.scheme();
    if list.allow_star && (is_http_family(protocol) || (!me.scheme.is_empty() && protocol == me.scheme)) {
        return Some(Match::Star);
    }
    if list.allow_self && net_source_matches(&me.as_source(), me, url, redirected) {
        return Some(Match::SelfKeyword);
    }
    if let Some(i) = list.sources.iter().position(|s| net_source_matches(s, me, url, redirected)) {
        return Some(Match::Source(i));
    }
    if list.allow_star && (protocol == "ws" || protocol == "wss") {
        return Some(Match::Star);
    }
    None
}

/// Which expression of `list` lets `url` load, for a document whose
/// self-origin is `me`. `redirected` is true when `url` was reached through a
/// redirect: paths are then ignored.
pub fn list_allows(matcher: Matcher, list: &SourceList, me: &SelfOrigin, url: &Url, redirected: bool) -> Option<Match> {
    match matcher {
        Matcher::Renderer => blink_list(list, me, url, redirected),
        Matcher::Browser => net_list(list, me, url, redirected),
    }
}

/// Whether one host-source or scheme-source matches `url`.
pub fn source_matches(matcher: Matcher, src: &HostSource, me: &SelfOrigin, url: &Url, redirected: bool) -> bool {
    match matcher {
        Matcher::Renderer => blink_source_matches(src, &me.scheme, url, redirected),
        Matcher::Browser => net_source_matches(src, me, url, redirected),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::directive::DirectiveName;
    use alloc::vec::Vec;

    fn allows(m: Matcher, list: &str, page: &str, url: &str) -> bool {
        let l = crate::source::parse_source_list(DirectiveName::ScriptSrc, list, &mut Vec::new());
        list_allows(m, &l, &SelfOrigin::of(&Url::parse(page).unwrap()), &Url::parse(url).unwrap(), false).is_some()
    }

    #[test]
    fn upgrades() {
        use Matcher::*;
        let page = "http://a.test/";
        for m in [Renderer, Browser] {
            assert!(allows(m, "http://a.test", page, "https://a.test/x"));
            assert!(allows(m, "http://a.test:80", page, "https://a.test/x"));
            assert!(!allows(m, "http://a.test:8080", page, "https://a.test:8080/x"));
            assert!(allows(m, "http://a.test:*", page, "https://a.test:8080/x"));
            assert!(!allows(m, "https://a.test", page, "http://a.test/x"));
            assert!(allows(m, "a.test", page, "https://a.test/x"));
            assert!(allows(m, "ws:", page, "wss://b.test/"));
            assert!(!allows(m, "http:", page, "ws://b.test/"));
            assert!(allows(m, "*", page, "wss://b.test/"));
            assert!(!allows(m, "*", page, "data:,x"));
            assert!(allows(m, "*.a.test", page, "http://b.a.test/"));
            assert!(!allows(m, "*.a.test", page, "http://a.test/"));
        }
        // An explicit :443 on an http expression: Blink upgrades, the browser does not.
        assert!(allows(Renderer, "http://a.test:443", page, "https://a.test/x"));
        assert!(!allows(Browser, "http://a.test:443", page, "https://a.test/x"));
        // 'self' on a non-default port, URL upgraded to https on the same port.
        assert!(allows(Renderer, "'self'", "http://a.test:8000/", "https://a.test:8000/x"));
        assert!(!allows(Browser, "'self'", "http://a.test:8000/", "https://a.test:8000/x"));
    }

    #[test]
    fn paths() {
        let page = "https://a.test/";
        assert!(allows(Matcher::Renderer, "a.test/js/", page, "https://a.test/js/x/y.js"));
        assert!(allows(Matcher::Renderer, "a.test/js/x.js", page, "https://a.test/js/%78.js"));
        assert!(!allows(Matcher::Renderer, "a.test/js/x.js", page, "https://a.test/js/x.js/"));
        assert!(!allows(Matcher::Renderer, "a.test/JS/", page, "https://a.test/js/x.js"));
        assert!(allows(Matcher::Renderer, "a.test/js/", page, "https://a.test/js%2fx.js"));
    }
}
