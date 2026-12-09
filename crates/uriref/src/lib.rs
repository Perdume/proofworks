//! Zero-dependency [RFC 3986](https://www.rfc-editor.org/rfc/rfc3986) URI
//! **reference resolution** (§5) — turn a relative reference into an absolute
//! URI against a base, exactly as `<a href>` resolution and every HTTP client's
//! redirect handling must.
//!
//! [`resolve`] implements the strict algorithm of §5.2 (Transform References +
//! Merge Paths + Remove Dot Segments + §5.3 recomposition). It is purely
//! syntactic: it does not decode or re-encode percent-escapes, lowercase the
//! scheme or host, or validate the authority — it moves path segments and
//! components the way the spec defines. [`remove_dot_segments`] is exposed on
//! its own.
//!
//! "Strict" means a reference that carries a scheme keeps it (`http:g` resolved
//! against `http://a/b` stays `http:g`), the behaviour RFC 3986 recommends and
//! that `net/url` uses.
//!
//! Two other readers of the same question live in their own modules, because
//! programs disagree with §5.2 and with each other:
//!
//! - [`python::urljoin`] is CPython 3.13 `urllib.parse.urljoin`, which leaves
//!   unknown schemes alone, keeps `..` in `//host/..` references and drops
//!   empty path segments;
//! - [`go::resolve_reference`] is Go 1.24 `url.Parse` + `ResolveReference` +
//!   `String`, which decodes and re-encodes the path and rejects bad escapes.
//!
//! Both are byte-exact against the real interpreters on a recorded corpus of
//! 10,421 pairs (`tests/join.rs`) and on fresh random pairs (`make live`).
//!
//! The crate is `#![no_std]` (only `alloc` is required), forbids
//! non-memory-safe code, and has zero external dependencies.
//!
//! # Example
//! ```
//! use uriref::{resolve, remove_dot_segments};
//! let base = "http://a/b/c/d;p?q";
//! assert_eq!(resolve(base, "g").unwrap(), "http://a/b/c/g");
//! assert_eq!(resolve(base, "../../g").unwrap(), "http://a/g");
//! assert_eq!(resolve(base, "?y").unwrap(), "http://a/b/c/d;p?y");
//! assert_eq!(resolve(base, "").unwrap(), "http://a/b/c/d;p?q");
//! assert_eq!(remove_dot_segments("/a/b/../c/./d"), "/a/c/d");
//! ```
#![no_std]
#![forbid(unsafe_code)]

extern crate alloc;

use alloc::borrow::ToOwned;
use alloc::string::String;

pub mod go;
pub mod python;

/// The five components of a URI reference (RFC 3986 §3). A component is `None`
/// when its delimiter is absent (`//` for authority, `?` for query, `#` for
/// fragment, `scheme:` for scheme); `path` is always present (possibly empty).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Parts<'a> {
    /// Scheme without the trailing `:`.
    pub scheme: Option<&'a str>,
    /// Authority (host[:port], userinfo) without the leading `//`.
    pub authority: Option<&'a str>,
    /// Path (may be empty).
    pub path: &'a str,
    /// Query without the leading `?`.
    pub query: Option<&'a str>,
    /// Fragment without the leading `#`.
    pub fragment: Option<&'a str>,
}

fn is_scheme(s: &str) -> bool {
    let b = s.as_bytes();
    if b.is_empty() || !b[0].is_ascii_alphabetic() {
        return false;
    }
    b.iter()
        .all(|&c| c.is_ascii_alphanumeric() || matches!(c, b'+' | b'-' | b'.'))
}

/// Split a URI reference into its components (RFC 3986 Appendix B), accepting
/// only a scheme that matches the §3.1 grammar.
pub fn parse(input: &str) -> Parts<'_> {
    let mut rest = input;

    let fragment = rest.find('#').map(|i| {
        let f = &rest[i + 1..];
        rest = &rest[..i];
        f
    });

    let query = rest.find('?').map(|i| {
        let q = &rest[i + 1..];
        rest = &rest[..i];
        q
    });

    // scheme: "<alpha><scheme-char>*:" where ':' comes before any '/'.
    let mut scheme = None;
    if let Some(colon) = rest.find(':') {
        let before_slash = rest[..colon].find('/').is_none();
        if before_slash && is_scheme(&rest[..colon]) {
            scheme = Some(&rest[..colon]);
            rest = &rest[colon + 1..];
        }
    }

    let authority = if let Some(after) = rest.strip_prefix("//") {
        let end = after.find('/').unwrap_or(after.len());
        let a = &after[..end];
        rest = &after[end..];
        Some(a)
    } else {
        None
    };

    Parts {
        scheme,
        authority,
        path: rest,
        query,
        fragment,
    }
}

/// Recompose components into a URI string (RFC 3986 §5.3).
fn recompose(p: &Parts<'_>) -> String {
    let mut out = String::new();
    if let Some(s) = p.scheme {
        out.push_str(s);
        out.push(':');
    }
    if let Some(a) = p.authority {
        out.push_str("//");
        out.push_str(a);
    }
    out.push_str(p.path);
    if let Some(q) = p.query {
        out.push('?');
        out.push_str(q);
    }
    if let Some(f) = p.fragment {
        out.push('#');
        out.push_str(f);
    }
    out
}

/// Remove `.` and `..` complete path segments (RFC 3986 §5.2.4).
pub fn remove_dot_segments(path: &str) -> String {
    let mut input = path;
    let mut out = String::with_capacity(path.len());
    while !input.is_empty() {
        if let Some(r) = input.strip_prefix("../") {
            input = r;
        } else if let Some(r) = input.strip_prefix("./") {
            input = r;
        } else if let Some(r) = input.strip_prefix("/./") {
            input = &input[2..]; // leave the leading '/'
            let _ = r;
        } else if input == "/." {
            input = "/";
        } else if let Some(r) = input.strip_prefix("/../") {
            input = &input[3..]; // leave the leading '/'
            let _ = r;
            pop_segment(&mut out);
        } else if input == "/.." {
            input = "/";
            pop_segment(&mut out);
        } else if input == "." || input == ".." {
            input = "";
        } else {
            // move the first path segment (initial '/' plus up to next '/').
            let start = usize::from(input.starts_with('/'));
            let end = match input[start..].find('/') {
                Some(i) => start + i,
                None => input.len(),
            };
            out.push_str(&input[..end]);
            input = &input[end..];
        }
    }
    out
}

fn pop_segment(out: &mut String) {
    match out.rfind('/') {
        Some(i) => out.truncate(i),
        None => out.clear(),
    }
}

/// Merge a relative-reference path with the base (RFC 3986 §5.2.3).
fn merge(base: &Parts<'_>, ref_path: &str) -> String {
    if base.authority.is_some() && base.path.is_empty() {
        let mut s = String::with_capacity(ref_path.len() + 1);
        s.push('/');
        s.push_str(ref_path);
        s
    } else {
        let cut = base.path.rfind('/').map(|i| i + 1).unwrap_or(0);
        let mut s = String::with_capacity(cut + ref_path.len());
        s.push_str(&base.path[..cut]);
        s.push_str(ref_path);
        s
    }
}

/// Resolve `reference` against absolute `base` (RFC 3986 §5.2, strict).
/// Returns `None` if `base` has no scheme (not an absolute URI).
pub fn resolve(base: &str, reference: &str) -> Option<String> {
    let b = parse(base);
    b.scheme?;
    let r = parse(reference);

    let (scheme, authority, path, query);
    let path_buf: String;

    if r.scheme.is_some() {
        scheme = r.scheme;
        authority = r.authority;
        path_buf = remove_dot_segments(r.path);
        path = path_buf.as_str();
        query = r.query;
    } else {
        scheme = b.scheme;
        if r.authority.is_some() {
            authority = r.authority;
            path_buf = remove_dot_segments(r.path);
            path = path_buf.as_str();
            query = r.query;
        } else {
            authority = b.authority;
            if r.path.is_empty() {
                path_buf = b.path.to_owned();
                path = path_buf.as_str();
                query = if r.query.is_some() { r.query } else { b.query };
            } else {
                if r.path.starts_with('/') {
                    path_buf = remove_dot_segments(r.path);
                } else {
                    path_buf = remove_dot_segments(&merge(&b, r.path));
                }
                path = path_buf.as_str();
                query = r.query;
            }
        }
    }

    Some(recompose(&Parts {
        scheme,
        authority,
        path,
        query,
        fragment: r.fragment,
    }))
}
