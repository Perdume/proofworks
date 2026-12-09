//! Source lists: `'self' https://*.example.com:8443/js/ 'nonce-...' ...`,
//! parsed the way Chromium's `ParseSourceList` and `ParseSource` do.
//!
//! Chromium tries each token as a host-source or scheme-source first, then as a
//! keyword, nonce or hash. A token that is none of these is dropped with a
//! console message and the rest of the list still applies.
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use crate::directive::DirectiveName;
use crate::hash::{self, Algorithm};
use crate::policy::{Diagnostic, DiagnosticKind};
use crate::url::decode_path;

/// The host part of a host-source.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HostPattern {
    /// `*` or `*.` in front.
    pub wildcard: bool,
    /// Lowercase host after `*.`; empty for a bare `*`. A trailing dot is kept,
    /// and then the pattern never equals a URL host without one.
    pub name: String,
}

/// The port part of a host-source.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PortPattern {
    /// No port: matches the default port of the URL's scheme.
    Unspecified,
    /// `:*`.
    Any,
    /// A number. Chromium accepts any decimal up to 2^31-1 (leading zeros too),
    /// so a value above 65535 parses but never matches.
    Number(u32),
}

/// A host-source or scheme-source expression.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HostSource {
    /// The expression as written.
    pub text: String,
    /// Lowercase scheme, when the expression names one.
    pub scheme: Option<String>,
    /// `None` for a scheme-source such as `https:`.
    pub host: Option<HostPattern>,
    /// The port pattern.
    pub port: PortPattern,
    /// The path, percent-decoded, without any `?query` or `#fragment`.
    pub path: Option<String>,
}

impl HostSource {
    /// Whether this is a scheme-source (`https:`, `data:`).
    pub fn is_scheme_only(&self) -> bool {
        self.host.is_none()
    }
}

/// A hash-source (`'sha256-...'`), decoded.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HashSource {
    /// The expression as written.
    pub text: String,
    /// The algorithm.
    pub algorithm: Algorithm,
    /// The decoded digest (base64 and base64url are the same to Chromium).
    pub digest: Vec<u8>,
}

/// What a token of a source list turned out to be.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TokenKind {
    /// `'none'`.
    None,
    /// `'self'`.
    SelfKeyword,
    /// `*`.
    Star,
    /// A host-source or scheme-source.
    Source,
    /// One of the quoted keywords.
    Keyword(Keyword),
    /// A nonce-source.
    Nonce,
    /// A hash-source.
    Hash,
    /// `'url-sha256-...'` or `'eval-sha256-...'`: parsed by Chromium but only
    /// used behind an experimental flag, so ignored.
    ExperimentalHash,
    /// A keyword that this directive does not take (`'inline-speculation-rules'`
    /// outside `script-src`/`script-src-elem`, anything but sources in
    /// `frame-ancestors`), dropped.
    NotHere,
    /// Not a valid source expression, dropped.
    Invalid,
}

/// Quoted keywords.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[allow(missing_docs)]
pub enum Keyword {
    UnsafeInline,
    UnsafeEval,
    WasmEval,
    WasmUnsafeEval,
    StrictDynamic,
    UnsafeHashes,
    ReportSample,
    ReportSha256,
    ReportSha384,
    ReportSha512,
    InlineSpeculationRules,
    TrustedTypesEval,
}

impl Keyword {
    /// The keyword with its quotes.
    pub fn as_str(self) -> &'static str {
        match self {
            Keyword::UnsafeInline => "'unsafe-inline'",
            Keyword::UnsafeEval => "'unsafe-eval'",
            Keyword::WasmEval => "'wasm-eval'",
            Keyword::WasmUnsafeEval => "'wasm-unsafe-eval'",
            Keyword::StrictDynamic => "'strict-dynamic'",
            Keyword::UnsafeHashes => "'unsafe-hashes'",
            Keyword::ReportSample => "'report-sample'",
            Keyword::ReportSha256 => "'report-sha256'",
            Keyword::ReportSha384 => "'report-sha384'",
            Keyword::ReportSha512 => "'report-sha512'",
            Keyword::InlineSpeculationRules => "'inline-speculation-rules'",
            Keyword::TrustedTypesEval => "'trusted-types-eval'",
        }
    }

    const ALL: [Keyword; 12] = [
        Keyword::UnsafeInline,
        Keyword::UnsafeEval,
        Keyword::WasmEval,
        Keyword::WasmUnsafeEval,
        Keyword::StrictDynamic,
        Keyword::UnsafeHashes,
        Keyword::ReportSample,
        Keyword::ReportSha256,
        Keyword::ReportSha384,
        Keyword::ReportSha512,
        Keyword::InlineSpeculationRules,
        Keyword::TrustedTypesEval,
    ];

    fn parse(token: &str) -> Option<Keyword> {
        Keyword::ALL.iter().copied().find(|k| k.as_str().eq_ignore_ascii_case(token))
    }
}

/// One token of a source list and what it parsed as.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Token {
    /// The token as written.
    pub text: String,
    /// What it is.
    pub kind: TokenKind,
}

/// A parsed source list.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
#[allow(missing_docs)]
pub struct SourceList {
    /// Host-sources and scheme-sources, in order.
    pub sources: Vec<HostSource>,
    pub allow_self: bool,
    pub allow_star: bool,
    pub allow_inline: bool,
    pub allow_inline_speculation_rules: bool,
    pub allow_eval: bool,
    pub allow_wasm_eval: bool,
    pub allow_wasm_unsafe_eval: bool,
    pub allow_dynamic: bool,
    pub allow_unsafe_hashes: bool,
    pub allow_trusted_types_eval: bool,
    pub report_sample: bool,
    /// The strongest `'report-shaNNN'` keyword.
    pub report_hash: Option<Algorithm>,
    /// Nonce values (after `'nonce-`), compared as exact strings.
    pub nonces: Vec<String>,
    pub hashes: Vec<HashSource>,
    /// Every token in order with what it parsed as.
    pub tokens: Vec<Token>,
}

impl SourceList {
    /// Whether nonces or hashes are present (they turn `'unsafe-inline'` off).
    pub fn has_nonce_or_hash(&self) -> bool {
        !self.nonces.is_empty() || !self.hashes.is_empty()
    }

    /// Whether the list allows nothing at all (`'none'`, an empty value, or
    /// only tokens that were dropped).
    pub fn is_none(&self) -> bool {
        self.sources.is_empty()
            && !self.allow_self
            && !self.allow_star
            && !self.allow_inline
            && !self.allow_inline_speculation_rules
            && !self.allow_eval
            && !self.allow_wasm_eval
            && !self.allow_wasm_unsafe_eval
            && !self.allow_dynamic
            && !self.allow_unsafe_hashes
            && !self.allow_trusted_types_eval
            && self.nonces.is_empty()
            && self.hashes.is_empty()
    }
}

/// CSP's whitespace: tab, line feed, form feed, carriage return, space.
pub(crate) fn is_csp_ws(c: char) -> bool {
    matches!(c, '\t' | '\n' | '\x0c' | '\r' | ' ')
}

fn diag(diags: &mut Vec<Diagnostic>, kind: DiagnosticKind, directive: DirectiveName, text: &str) {
    diags.push(Diagnostic { kind, directive: Some(directive.as_str().to_string()), text: text.to_string() });
}

/// Parse a source list for `directive`, pushing Chromium's console messages to
/// `diags`.
pub fn parse_source_list(directive: DirectiveName, value: &str, diags: &mut Vec<Diagnostic>) -> SourceList {
    let value = value.trim_matches(is_csp_ws);
    let mut list = SourceList::default();
    if value.eq_ignore_ascii_case("'none'") {
        list.tokens.push(Token { text: value.to_string(), kind: TokenKind::None });
        return list;
    }
    let tokens: Vec<&str> = value.split(is_csp_ws).filter(|t| !t.is_empty()).collect();
    let mut contains_none = false;
    for &t in &tokens {
        let kind = parse_token(directive, t, &mut list, diags);
        if kind == TokenKind::None {
            contains_none = true;
        }
        list.tokens.push(Token { text: t.to_string(), kind });
    }
    if contains_none
        && tokens.iter().any(|t| !t.eq_ignore_ascii_case("'report-sample'") && !t.eq_ignore_ascii_case("'none'"))
    {
        diag(diags, DiagnosticKind::NoneWithOthers, directive, "'none'");
    }
    list
}

fn parse_token(directive: DirectiveName, t: &str, list: &mut SourceList, diags: &mut Vec<Diagnostic>) -> TokenKind {
    if t.eq_ignore_ascii_case("'none'") {
        return TokenKind::None;
    }
    if t.eq_ignore_ascii_case("'self'") {
        list.allow_self = true;
        return TokenKind::SelfKeyword;
    }
    if t == "*" {
        list.allow_star = true;
        return TokenKind::Star;
    }
    if DirectiveName::parse(t).is_some() {
        diag(diags, DiagnosticKind::SourceLooksLikeDirective, directive, t);
    }
    if let Some(src) = parse_source(directive, t, diags) {
        list.sources.push(src);
        return TokenKind::Source;
    }
    if directive == DirectiveName::FrameAncestors {
        diag(diags, DiagnosticKind::NotForFrameAncestors, directive, t);
        return TokenKind::NotHere;
    }
    if let Some(k) = Keyword::parse(t) {
        match k {
            Keyword::UnsafeInline => list.allow_inline = true,
            Keyword::InlineSpeculationRules => {
                if matches!(directive, DirectiveName::ScriptSrc | DirectiveName::ScriptSrcElem) {
                    list.allow_inline_speculation_rules = true;
                } else {
                    diag(diags, DiagnosticKind::KeywordNotHere, directive, t);
                    return TokenKind::NotHere;
                }
            }
            Keyword::UnsafeEval => list.allow_eval = true,
            Keyword::WasmEval => list.allow_wasm_eval = true,
            Keyword::WasmUnsafeEval => list.allow_wasm_unsafe_eval = true,
            Keyword::StrictDynamic => list.allow_dynamic = true,
            Keyword::UnsafeHashes => list.allow_unsafe_hashes = true,
            Keyword::ReportSha256 => list.report_hash = list.report_hash.max(Some(Algorithm::Sha256)),
            Keyword::ReportSha384 => list.report_hash = list.report_hash.max(Some(Algorithm::Sha384)),
            Keyword::ReportSha512 => list.report_hash = Some(Algorithm::Sha512),
            Keyword::ReportSample => list.report_sample = true,
            Keyword::TrustedTypesEval => list.allow_trusted_types_eval = true,
        }
        return TokenKind::Keyword(k);
    }
    if let Some(n) = parse_nonce(t) {
        list.nonces.push(n);
        return TokenKind::Nonce;
    }
    if let Some((algorithm, digest)) = parse_quoted_hash(t) {
        list.hashes.push(HashSource { text: t.to_string(), algorithm, digest });
        return TokenKind::Hash;
    }
    for prefix in ["'url-", "'eval-"] {
        if t.len() > prefix.len()
            && t[..prefix.len()].eq_ignore_ascii_case(prefix)
            && t.ends_with('\'')
            && parse_unquoted_hash(&t[prefix.len()..t.len() - 1]).is_some()
        {
            return TokenKind::ExperimentalHash;
        }
    }
    diag(diags, DiagnosticKind::InvalidSource, directive, t);
    TokenKind::Invalid
}

/// `'nonce-<base64-value>'` (prefix case-insensitive) → the value.
pub fn parse_nonce(t: &str) -> Option<String> {
    if t.len() < 8 || !t.as_bytes()[..7].eq_ignore_ascii_case(b"'nonce-") || !t.ends_with('\'') {
        return None;
    }
    let v = &t[7..t.len() - 1];
    if hash::is_base64_value(v) { Some(v.to_string()) } else { None }
}

fn parse_quoted_hash(t: &str) -> Option<(Algorithm, Vec<u8>)> {
    if t.len() < 2 || !t.starts_with('\'') || !t.ends_with('\'') {
        return None;
    }
    parse_unquoted_hash(&t[1..t.len() - 1])
}

/// `sha256-<base64>` and the other prefixes Chromium accepts (`sha-256-`,
/// `ed25519-`, case-insensitive) → algorithm and decoded digest.
pub fn parse_unquoted_hash(t: &str) -> Option<(Algorithm, Vec<u8>)> {
    const PREFIXES: [(&str, Algorithm); 7] = [
        ("sha256-", Algorithm::Sha256),
        ("sha384-", Algorithm::Sha384),
        ("sha512-", Algorithm::Sha512),
        ("sha-256-", Algorithm::Sha256),
        ("sha-384-", Algorithm::Sha384),
        ("sha-512-", Algorithm::Sha512),
        ("ed25519-", Algorithm::Ed25519),
    ];
    for (p, alg) in PREFIXES {
        if t.len() >= p.len() && t.as_bytes()[..p.len()].eq_ignore_ascii_case(p.as_bytes()) {
            let v = &t[p.len()..];
            if !hash::is_base64_value(v) {
                return None;
            }
            return hash::decode_lenient(v).map(|d| (alg, d));
        }
    }
    None
}

fn parse_scheme(s: &str) -> Option<String> {
    let b = s.as_bytes();
    if b.is_empty() || !b[0].is_ascii_alphabetic() {
        return None;
    }
    if !b[1..].iter().all(|&c| c.is_ascii_alphanumeric() || matches!(c, b'+' | b'-' | b'.')) {
        return None;
    }
    Some(s.to_ascii_lowercase())
}

fn parse_host(h: &str) -> Option<HostPattern> {
    if h.is_empty() {
        return None;
    }
    let (wildcard, rest) = if let Some(r) = h.strip_prefix('*') {
        if r.is_empty() {
            return Some(HostPattern { wildcard: true, name: String::new() });
        }
        (true, r.strip_prefix('.')?)
    } else {
        (false, h)
    };
    if rest.is_empty() {
        return None;
    }
    let pieces: Vec<&str> = rest.split('.').collect();
    for (i, p) in pieces.iter().enumerate() {
        if (p.is_empty() && i + 1 < pieces.len()) || !p.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'-') {
            return None;
        }
    }
    Some(HostPattern { wildcard, name: rest.to_ascii_lowercase() })
}

fn parse_port(p: &str) -> Option<PortPattern> {
    if p.is_empty() {
        return None;
    }
    if p == "*" {
        return Some(PortPattern::Any);
    }
    if !p.bytes().all(|c| c.is_ascii_digit()) {
        return None;
    }
    let digits = p.trim_start_matches('0');
    if digits.len() > 10 {
        return None;
    }
    let v: u64 = if digits.is_empty() { 0 } else { digits.parse().ok()? };
    if v > i32::MAX as u64 {
        return None;
    }
    Some(PortPattern::Number(v as u32))
}

/// Parse a host-source or scheme-source (Chromium's `ParseSource`).
pub fn parse_source(directive: DirectiveName, expr: &str, diags: &mut Vec<Diagnostic>) -> Option<HostSource> {
    let mut src =
        HostSource { text: expr.to_string(), scheme: None, host: None, port: PortPattern::Unspecified, path: None };
    let mut e = expr;
    let mut pos = e.find([':', '/']);
    if let Some(p) = pos {
        if e.as_bytes()[p] == b':' {
            if p + 1 == e.len() {
                src.scheme = Some(parse_scheme(&e[..p])?);
                return Some(src);
            }
            if e.as_bytes()[p + 1] == b'/' {
                if p + 2 >= e.len() || e.as_bytes()[p + 2] != b'/' {
                    return None;
                }
                src.scheme = Some(parse_scheme(&e[..p])?);
                e = &e[p + 3..];
                pos = e.find([':', '/']);
            }
        }
    }
    let host_text = match pos {
        Some(p) => &e[..p],
        None => e,
    };
    src.host = Some(parse_host(host_text)?);
    let Some(p) = pos else { return Some(src) };
    e = &e[p..];
    if let Some(after) = e.strip_prefix(':') {
        let port_end = after.find('/');
        let port = match port_end {
            Some(k) => &after[..k],
            None => after,
        };
        src.port = parse_port(port)?;
        match port_end {
            None => return Some(src),
            Some(k) => e = &after[k..],
        }
    }
    if e.is_empty() {
        return Some(src);
    }
    let cut = e.find(['#', '?']);
    let path = match cut {
        Some(k) => &e[..k],
        None => e,
    };
    if !path.starts_with('/') {
        return None;
    }
    if cut.is_some() {
        // Chromium names the path from its '/', query or fragment included.
        diag(diags, DiagnosticKind::PathQueryOrFragment, directive, e);
    }
    src.path = Some(decode_path(path));
    Some(src)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn src(e: &str) -> Option<HostSource> {
        parse_source(DirectiveName::ScriptSrc, e, &mut Vec::new())
    }

    #[test]
    fn sources() {
        let s = src("https://*.Example.com:8443/js/").unwrap();
        assert_eq!(s.scheme.as_deref(), Some("https"));
        assert_eq!(s.host, Some(HostPattern { wildcard: true, name: "example.com".into() }));
        assert_eq!(s.port, PortPattern::Number(8443));
        assert_eq!(s.path.as_deref(), Some("/js/"));
        assert!(src("https:").unwrap().is_scheme_only());
        assert_eq!(src("example.com:443").unwrap().port, PortPattern::Number(443));
        assert_eq!(src("*:*").unwrap().port, PortPattern::Any);
        assert_eq!(src("a.test:0080").unwrap().port, PortPattern::Number(80));
        assert_eq!(src("a.test:99999").unwrap().port, PortPattern::Number(99999));
        assert_eq!(src("a.test.").unwrap().host.unwrap().name, "a.test.");
        // Chromium reads "a.test:" as a scheme-source: "a.test" is a valid scheme.
        assert_eq!(src("a.test:").unwrap().scheme.as_deref(), Some("a.test"));
        assert_eq!(src("a.test/%7e/x?q").unwrap().path.as_deref(), Some("/~/x"));
        for bad in [
            "*.",
            "a..b",
            "a.*.b",
            "https:/a",
            "https://",
            "a.test:8x",
            "'self",
            "1:2:3",
            "[::1]",
            "a_b.test",
            "http://a.test:99999999999",
        ] {
            assert!(src(bad).is_none(), "{bad}");
        }
    }

    #[test]
    fn lists() {
        let mut d = Vec::new();
        let l = parse_source_list(
            DirectiveName::ScriptSrc,
            " 'SELF' * 'nonce-abc=' 'sha256-47DEQpj8HBSa-_TImW-5JCeuQeRkm5NMpJWZG3hSuFU' 'unsafe-inline' 'strict-dynamic' bogus' 'url-sha256-abc' ",
            &mut d,
        );
        assert!(l.allow_self && l.allow_star && l.allow_inline && l.allow_dynamic);
        assert_eq!(l.nonces, ["abc="]);
        assert_eq!(l.hashes[0].digest, crate::hash::sha256(b"").to_vec());
        assert_eq!(l.tokens.last().unwrap().kind, TokenKind::ExperimentalHash);
        assert_eq!(l.tokens[6].kind, TokenKind::Invalid);
        let none = parse_source_list(DirectiveName::ImgSrc, "'none'", &mut d);
        assert!(none.is_none());
    }
}
