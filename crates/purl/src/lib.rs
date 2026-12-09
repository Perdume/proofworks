//! `purl` — a zero-dependency Package URL (purl) parser, normalizer and
//! canonical encoder.
//!
//! A [Package URL](https://github.com/package-url/purl-spec) identifies a
//! software package across ecosystems, e.g. `pkg:npm/@babel/core@7.0.0` or
//! `pkg:deb/debian/curl@7.50.3-1?arch=i386`. It is the backbone identifier of
//! SBOM formats (CycloneDX, SPDX) and vulnerability feeds (OSV, GHSA), so every
//! supply-chain tool must agree on *exactly* how a purl string parses and
//! re-serializes — or two tools will mint different identifiers for the same
//! package and silently miss matches.
//!
//! This crate is a faithful port of the behavior of
//! [`packageurl-go`](https://github.com/package-url/packageurl-go) v0.1.7 — the
//! implementation embedded in Syft and Grype, the most widely deployed SBOM/scan
//! tools. It reproduces the `FromString` → `Normalize` → `ToString` pipeline
//! byte-for-byte on 6,996 differential cases (see `tests/reference.rs`),
//! including the fiddly parts: per-segment percent decoding, `pkg:/`/`pkg://`
//! slash stripping, right-most `@`/`/` splitting, npm scope rules, qualifier
//! sorting / key-lowercasing / empty-value dropping / duplicate rejection,
//! subpath `.`/`..` rules, and every per-type custom rule (pypi `_`→`-`,
//! huggingface version lowercasing, mlflow databricks casing,
//! chrome-extension / cpan / julia / otp / swift / vcpkg / vscode-extension
//! constraints).
//!
//! # Scope
//!
//! The purl spec mandates UTF-8 components. `packageurl-go` stores raw decoded
//! *bytes* and relies on Go's JSON encoder to lossily replace invalid UTF-8;
//! this crate instead rejects a component that is not valid UTF-8 after
//! percent-decoding (which is strictly more spec-correct). Case normalization
//! (type, qualifier keys, and the per-type name/version lowercasing) is ASCII —
//! matching every example in the spec.
//!
//! # Zero dependencies
//!
//! `#![no_std]` + `alloc`, `#![forbid(unsafe_code)]`, no external crates, builds
//! for `wasm32-unknown-unknown`. The `std` feature only gates the `purl` CLI.

#![no_std]
#![forbid(unsafe_code)]

extern crate alloc;

use alloc::borrow::ToOwned;
use alloc::string::String;
use alloc::vec::Vec;
use core::fmt;

/// A parsed, normalized Package URL.
///
/// All fields are already in canonical (normalized, percent-decoded) form.
/// Use [`PackageUrl::canonical`] (or the [`fmt::Display`] impl) to produce the
/// canonical `pkg:` string.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PackageUrl {
    /// The package type, lowercased (e.g. `npm`, `deb`, `golang`).
    pub ty: String,
    /// The namespace, percent-decoded (`/`-joined, may be empty).
    pub namespace: String,
    /// The name, percent-decoded.
    pub name: String,
    /// The version, percent-decoded (may be empty).
    pub version: String,
    /// Qualifiers: normalized (lowercased keys, non-empty values, sorted by key,
    /// no duplicates), values percent-decoded.
    pub qualifiers: Vec<Qualifier>,
    /// The subpath, percent-decoded, with leading/trailing `/` trimmed.
    pub subpath: String,
}

/// A single `key=value` qualifier. `key` is lowercase; `value` is decoded.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Qualifier {
    pub key: String,
    pub value: String,
}

/// Why a purl string is not a valid Package URL.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ParseError {
    /// The string does not start with the `pkg:` scheme.
    BadScheme,
    /// There is no `/` separating the type from the rest.
    MissingTypeOrName,
    /// The name component is empty.
    MissingName,
    /// A `%` was not followed by two hex digits.
    BadPercentEncoding,
    /// A percent-decoded component is not valid UTF-8 (out of this crate's scope).
    NonUtf8Component,
    /// A qualifier segment contained a `;` separator (not allowed).
    BadQualifierSeparator,
    /// A qualifier key is empty or malformed.
    BadQualifierKey,
    /// Two qualifiers normalized to the same key.
    DuplicateQualifierKey,
    /// The type does not match the purl type grammar.
    InvalidType,
    /// A subpath segment other than the first is `.` or `..`.
    InvalidSubpath,
    /// A per-type custom rule was violated (message explains which).
    CustomRule(&'static str),
}

impl fmt::Display for ParseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let s = match self {
            ParseError::BadScheme => "purl scheme is not \"pkg:\"",
            ParseError::MissingTypeOrName => "purl is missing type or name",
            ParseError::MissingName => "purl is missing name",
            ParseError::BadPercentEncoding => "invalid percent-encoding",
            ParseError::NonUtf8Component => "component is not valid UTF-8",
            ParseError::BadQualifierSeparator => "invalid ';' separator in qualifiers",
            ParseError::BadQualifierKey => "invalid qualifier key",
            ParseError::DuplicateQualifierKey => "duplicate qualifier key",
            ParseError::InvalidType => "invalid type",
            ParseError::InvalidSubpath => "invalid subpath segment",
            ParseError::CustomRule(m) => m,
        };
        f.write_str(s)
    }
}

const HEX: &[u8; 16] = b"0123456789ABCDEF";

#[inline]
fn unhex(c: u8) -> u8 {
    match c {
        b'0'..=b'9' => c - b'0',
        b'a'..=b'f' => c - b'a' + 10,
        b'A'..=b'F' => c - b'A' + 10,
        _ => 0,
    }
}

/// Percent-decode to raw bytes. Mirrors Go's `url.PathUnescape`: a `%` must be
/// followed by two hex digits, and `+` is left literal (not turned into space).
fn percent_decode_bytes(s: &str) -> Result<Vec<u8>, ParseError> {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' {
            if i + 2 >= b.len() || !b[i + 1].is_ascii_hexdigit() || !b[i + 2].is_ascii_hexdigit() {
                return Err(ParseError::BadPercentEncoding);
            }
            out.push((unhex(b[i + 1]) << 4) | unhex(b[i + 2]));
            i += 3;
        } else {
            out.push(b[i]);
            i += 1;
        }
    }
    Ok(out)
}

/// Percent-decode a component and require the result to be valid UTF-8.
fn percent_decode(s: &str) -> Result<String, ParseError> {
    String::from_utf8(percent_decode_bytes(s)?).map_err(|_| ParseError::NonUtf8Component)
}

/// Percent-decode a subpath by decoding each `/`-separated segment on its own,
/// so an encoded slash inside a segment is not a segment separator.
fn percent_decode_subpath(s: &str) -> Result<String, ParseError> {
    if !s.contains('%') {
        return Ok(s.to_owned());
    }
    let mut out = String::new();
    for (i, seg) in s.split('/').enumerate() {
        if i > 0 {
            out.push('/');
        }
        out.push_str(&percent_decode(seg)?);
    }
    Ok(out)
}

#[inline]
fn is_unreserved(c: u8) -> bool {
    // Identical set for purl path segments AND qualifier key/values:
    // alphanumerics plus '-', '.', '_', '~', ':'.
    c.is_ascii_alphanumeric() || c == b'-' || c == b'.' || c == b'_' || c == b'~' || c == b':'
}

fn write_pct_byte(b: &mut String, c: u8) {
    b.push('%');
    b.push(HEX[(c >> 4) as usize] as char);
    b.push(HEX[(c & 0x0f) as usize] as char);
}

/// Percent-encode a component as a single path segment (encodes every byte that
/// is not unreserved, including `/`).
fn write_segment(b: &mut String, s: &str) {
    for &c in s.as_bytes() {
        if is_unreserved(c) {
            b.push(c as char);
        } else {
            write_pct_byte(b, c);
        }
    }
}

/// Percent-encode a subpath, keeping `/` as a literal separator.
fn write_subpath(b: &mut String, s: &str) {
    for &c in s.as_bytes() {
        if c == b'/' {
            b.push('/');
        } else if is_unreserved(c) {
            b.push(c as char);
        } else {
            write_pct_byte(b, c);
        }
    }
}

fn valid_qualifier_key(key: &str) -> bool {
    let b = key.as_bytes();
    if b.is_empty() {
        return false;
    }
    let c = b[0];
    if !(c.is_ascii_alphabetic() || c == b'.' || c == b'-' || c == b'_') {
        return false;
    }
    b[1..]
        .iter()
        .all(|&c| c.is_ascii_alphanumeric() || c == b'.' || c == b'-' || c == b'_')
}

fn valid_type(ty: &str) -> bool {
    let b = ty.as_bytes();
    if b.is_empty() {
        return false;
    }
    let c = b[0];
    if !(c.is_ascii_alphabetic() || c == b'.' || c == b'-' || c == b'+') {
        return false;
    }
    b[1..]
        .iter()
        .all(|&c| c.is_ascii_alphanumeric() || c == b'.' || c == b'-' || c == b'+')
}

fn valid_chrome_ext_name(name: &str) -> bool {
    name.len() == 32 && name.bytes().all(|c| c.is_ascii_lowercase())
}

fn valid_chrome_ext_version(v: &str) -> bool {
    let mut segments = 1usize;
    let mut digits = 0usize;
    for &c in v.as_bytes() {
        if c.is_ascii_digit() {
            digits += 1;
        } else if c == b'.' {
            if digits == 0 {
                return false;
            }
            segments += 1;
            digits = 0;
        } else {
            return false;
        }
    }
    digits > 0 && segments <= 4
}

fn parse_qualifiers(raw: &str) -> Result<Vec<Qualifier>, ParseError> {
    let mut q = Vec::new();
    let mut rest = raw;
    while !rest.is_empty() {
        let pair = match rest.split_once('&') {
            Some((head, tail)) => {
                rest = tail;
                head
            }
            None => {
                let head = rest;
                rest = "";
                head
            }
        };
        if pair.contains(';') {
            return Err(ParseError::BadQualifierSeparator);
        }
        if pair.is_empty() {
            continue;
        }
        let (k, v) = pair.split_once('=').unwrap_or((pair, ""));
        let key = k.to_ascii_lowercase();
        if !valid_qualifier_key(&key) {
            return Err(ParseError::BadQualifierKey);
        }
        let value = percent_decode(v)?;
        q.push(Qualifier { key, value });
    }
    Ok(q)
}

/// Parse `<namespace>/<name>@<version>` into decoded components, following the
/// spec's right-most-split "how to parse" procedure.
fn separate_nnv(ty: &str, remainder: &str) -> Result<(String, String, String), ParseError> {
    // A leading '@' is a scope, valid only for npm and only with a '/'.
    if ty != "npm" && remainder.starts_with('@') {
        return Err(ParseError::MissingName);
    }
    if ty == "npm" && remainder.starts_with('@') && !remainder.contains('/') {
        return Err(ParseError::MissingName);
    }

    let mut rem = remainder;
    let mut version = String::new();
    // Split once from the right on '@' — but only if '@' is past position 0.
    if let Some(idx) = rem.rfind('@') {
        if idx > 0 {
            version = percent_decode(&rem[idx + 1..])?;
            rem = &rem[..idx];
        }
    }

    // Split once from the right on '/': rhs is the name, lhs is the namespace.
    let (ns_part, name_enc) = match rem.rfind('/') {
        Some(idx) => (&rem[..idx], &rem[idx + 1..]),
        None => ("", rem),
    };
    let name = percent_decode(name_enc)?;

    let mut ns = String::new();
    for seg in ns_part.split('/') {
        if seg.is_empty() {
            continue;
        }
        if !ns.is_empty() {
            ns.push('/');
        }
        ns.push_str(&percent_decode(seg)?);
    }

    if name.is_empty() {
        return Err(ParseError::MissingName);
    }
    Ok((ns, name, version))
}

fn type_adjust_namespace(ty: &str, ns: String) -> String {
    match ty {
        "alpm" | "apk" | "bitbucket" | "brew" | "composer" | "deb" | "github" | "golang"
        | "rpm" | "qpkg" => ns.to_ascii_lowercase(),
        _ => ns,
    }
}

fn adjust_mlflow_name(name: &str, qualifiers: &[Qualifier]) -> String {
    for q in qualifiers {
        if q.key == "repository_url" {
            if q.value.contains("databricks") {
                return name.to_ascii_lowercase();
            }
            return name.to_owned();
        }
    }
    name.to_owned()
}

fn type_adjust_name(ty: &str, name: &str, qualifiers: &[Qualifier]) -> String {
    match ty {
        "alpm" | "apk" | "bitbucket" | "bitnami" | "brew" | "chrome-extension" | "composer"
        | "deb" | "github" | "golang" => name.to_ascii_lowercase(),
        "pypi" => name.replace('_', "-").to_ascii_lowercase(),
        "mlflow" => adjust_mlflow_name(name, qualifiers),
        _ => name.to_owned(),
    }
}

fn type_adjust_version(ty: &str, version: &str) -> String {
    match ty {
        "huggingface" => version.to_ascii_lowercase(),
        _ => version.to_owned(),
    }
}

fn normalize_qualifiers(q: &mut Vec<Qualifier>) -> Result<(), ParseError> {
    let mut normed: Vec<Qualifier> = Vec::with_capacity(q.len());
    for item in q.iter() {
        if item.key.is_empty() {
            return Err(ParseError::BadQualifierKey);
        }
        if item.value.is_empty() {
            continue;
        }
        let key = item.key.to_ascii_lowercase();
        if !valid_qualifier_key(&key) {
            return Err(ParseError::BadQualifierKey);
        }
        normed.push(Qualifier {
            key,
            value: item.value.clone(),
        });
    }
    normed.sort_by(|a, b| a.key.cmp(&b.key));
    for w in normed.windows(2) {
        if w[0].key == w[1].key {
            return Err(ParseError::DuplicateQualifierKey);
        }
    }
    *q = normed;
    Ok(())
}

fn valid_custom_rules(p: &PackageUrl) -> Result<(), ParseError> {
    match p.ty.as_str() {
        "chrome-extension" => {
            if !p.namespace.is_empty() {
                return Err(ParseError::CustomRule(
                    "a chrome-extension purl must not have a namespace",
                ));
            }
            if !valid_chrome_ext_name(&p.name) {
                return Err(ParseError::CustomRule(
                    "a chrome-extension name must be 32 lowercase ASCII letters",
                ));
            }
            if !p.version.is_empty() && !valid_chrome_ext_version(&p.version) {
                return Err(ParseError::CustomRule(
                    "a chrome-extension version must be 1 to 4 dot-separated integers",
                ));
            }
        }
        "cpan" => {
            if p.namespace.to_ascii_uppercase() != p.namespace {
                return Err(ParseError::CustomRule(
                    "a cpan purl namespace must use uppercase characters",
                ));
            }
            if p.name.contains("::") {
                return Err(ParseError::CustomRule(
                    "a cpan distribution name must not contain '::'",
                ));
            }
        }
        "julia" => {
            if !p.namespace.is_empty() {
                return Err(ParseError::CustomRule("a julia purl must not have a namespace"));
            }
            if !p.qualifiers.iter().any(|q| q.key == "uuid") {
                return Err(ParseError::CustomRule("a julia purl must have a uuid qualifier"));
            }
        }
        "otp" => {
            if !p.namespace.is_empty() {
                return Err(ParseError::CustomRule("an otp purl must not have a namespace"));
            }
        }
        "swift" => {
            if p.namespace.is_empty() {
                return Err(ParseError::CustomRule("a swift purl requires a namespace"));
            }
        }
        "vcpkg" => {
            if !p.namespace.is_empty() {
                return Err(ParseError::CustomRule("a vcpkg purl must not have a namespace"));
            }
        }
        "vscode-extension" => {
            if p.namespace.is_empty() {
                return Err(ParseError::CustomRule(
                    "a vscode-extension purl requires a namespace",
                ));
            }
        }
        _ => {}
    }
    Ok(())
}

impl PackageUrl {
    /// Parse and normalize a purl string.
    pub fn parse(purl: &str) -> Result<PackageUrl, ParseError> {
        // Scheme (case-insensitive "pkg:").
        if purl.len() < 4 || !purl.as_bytes()[..4].eq_ignore_ascii_case(b"pkg:") {
            return Err(ParseError::BadScheme);
        }
        let mut remainder = &purl[4..];

        // Strip any leading slashes (handles `pkg:/` and `pkg://`).
        while let Some(r) = remainder.strip_prefix('/') {
            remainder = r;
        }

        // Fragment (subpath) is everything after the first '#'.
        let mut subpath = String::new();
        if let Some(idx) = remainder.find('#') {
            subpath = percent_decode_subpath(&remainder[idx + 1..])?;
            remainder = &remainder[..idx];
        }

        // Query (qualifiers) is everything after the first '?'.
        let mut raw_query = "";
        if let Some(idx) = remainder.find('?') {
            raw_query = &remainder[idx + 1..];
            remainder = &remainder[..idx];
        }

        // Type is up to the first '/'.
        let (ty_raw, rest) = remainder
            .split_once('/')
            .ok_or(ParseError::MissingTypeOrName)?;
        let ty = ty_raw.to_ascii_lowercase();

        let qualifiers = parse_qualifiers(raw_query)?;
        let (namespace, name, version) = separate_nnv(&ty, rest)?;

        let mut p = PackageUrl {
            ty,
            namespace,
            name,
            version,
            qualifiers,
            subpath,
        };
        p.normalize()?;
        Ok(p)
    }

    fn normalize(&mut self) -> Result<(), ParseError> {
        let ty = self.ty.to_ascii_lowercase();
        if !valid_type(&ty) {
            return Err(ParseError::InvalidType);
        }
        let namespace = self.namespace.trim_matches('/').to_owned();
        normalize_qualifiers(&mut self.qualifiers)?;
        if self.name.is_empty() {
            return Err(ParseError::MissingName);
        }
        // A '.'/'..' segment is only allowed at index 0 (checked on the
        // untrimmed subpath), then leading/trailing '/' are trimmed.
        for (i, seg) in self.subpath.split('/').enumerate() {
            if i != 0 && (seg == "." || seg == "..") {
                return Err(ParseError::InvalidSubpath);
            }
        }
        let subpath = self.subpath.trim_matches('/').to_owned();

        self.namespace = type_adjust_namespace(&ty, namespace);
        self.name = type_adjust_name(&ty, &self.name, &self.qualifiers);
        self.version = type_adjust_version(&ty, &self.version);
        self.subpath = subpath;
        self.ty = ty;
        valid_custom_rules(self)
    }

    /// The canonical `pkg:` string for this purl.
    pub fn canonical(&self) -> String {
        let mut b = String::new();
        b.push_str("pkg:");
        b.push_str(&self.ty);

        if !self.namespace.is_empty() {
            for seg in self.namespace.split('/') {
                if !seg.is_empty() {
                    b.push('/');
                    write_segment(&mut b, seg);
                }
            }
        }

        b.push('/');
        write_segment(&mut b, &self.name);

        if !self.version.is_empty() {
            b.push('@');
            write_segment(&mut b, &self.version);
        }

        if !self.qualifiers.is_empty() {
            b.push('?');
            b.push_str(&self.qualifiers_string());
        }

        if !self.subpath.is_empty() {
            b.push('#');
            write_subpath(&mut b, &self.subpath);
        }
        b
    }

    /// The canonical `?`-less qualifier string (sorted, percent-encoded).
    pub fn qualifiers_string(&self) -> String {
        let mut sorted: Vec<&Qualifier> = self.qualifiers.iter().collect();
        sorted.sort_by(|a, b| a.key.cmp(&b.key));
        let mut b = String::new();
        for (i, q) in sorted.iter().enumerate() {
            if i > 0 {
                b.push('&');
            }
            write_segment(&mut b, &q.key);
            b.push('=');
            write_segment(&mut b, &q.value);
        }
        b
    }

    /// Look up a qualifier value by key (keys are lowercase).
    pub fn qualifier(&self, key: &str) -> Option<&str> {
        self.qualifiers
            .iter()
            .find(|q| q.key == key)
            .map(|q| q.value.as_str())
    }
}

impl fmt::Display for PackageUrl {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.canonical())
    }
}

/// Convenience: parse a purl string into a [`PackageUrl`].
pub fn parse(purl: &str) -> Result<PackageUrl, ParseError> {
    PackageUrl::parse(purl)
}

/// Convenience: `true` if `purl` is a valid Package URL.
pub fn is_valid(purl: &str) -> bool {
    PackageUrl::parse(purl).is_ok()
}

/// Convenience: parse then re-emit the canonical form, or `None` if invalid.
pub fn canonicalize(purl: &str) -> Option<String> {
    PackageUrl::parse(purl).ok().map(|p| p.canonical())
}
