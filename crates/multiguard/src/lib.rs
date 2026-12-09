//! multiguard: a multipart/form-data verifier that accepts a body only when
//! the major form parsers all read it as the same list of fields and files,
//! and otherwise names the rule that makes it ambiguous.
//!
//! Go, Starlette (FastAPI), Werkzeug (Flask), Django, busboy (Express),
//! formidable, Node's fetch, multer (axum), Rack and PHP split on the corners
//! of RFC 7578 and RFC 2046: where a part ends, which of two headers counts,
//! how a parameter is unquoted, what a filename means. Each split lets a
//! front end (a WAF, an upload scanner, a Go gateway) check one set of fields
//! while the application acts on another. multiguard sits in front and only
//! lets through bodies on which they agree.
//!
//! ```
//! let ct = b"multipart/form-data; boundary=X";
//! let body = b"--X\r\nContent-Disposition: form-data; name=\"f\"\r\n\r\nv\r\n--X--\r\n";
//! let form = multiguard::verify(ct, body).unwrap();
//! assert_eq!(form.parts[0].name, "f");
//! assert_eq!(form.data(body, &form.parts[0]), b"v");
//!
//! // Django ends the part at `--X` even without CRLF before it.
//! let body = b"--X\r\nContent-Disposition: form-data; name=\"f\"\r\n\r\na--X b\r\n--X--\r\n";
//! let err = multiguard::verify(ct, body).unwrap_err();
//! assert_eq!(err.rule.code(), "B04");
//! ```
//!
//! `no_std` + `alloc`, no dependencies, no `unsafe` (`#![forbid(unsafe_code)]`).
#![no_std]
#![forbid(unsafe_code)]

extern crate alloc;
#[cfg(feature = "std")]
extern crate std;

pub mod filename;
mod parse;
pub mod rules;

use alloc::string::String;
use alloc::vec::Vec;
use core::fmt;
use core::ops::Range;

pub use rules::{Rule, Target, Targets};

/// What to check.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Policy {
    /// The parsers that must all read an accepted body the same way.
    /// Framing rules always apply; a semantic rule applies when it protects
    /// one of these parsers.
    pub targets: Targets,
    /// Also apply the policy rules (P01: filenames that are unsafe as a path).
    pub policy_rules: bool,
}

impl Policy {
    /// Every recorded parser, plus the policy rules. The default.
    pub const STRICT: Policy = Policy {
        targets: Targets::ALL,
        policy_rules: true,
    };
    /// Every recorded parser, no policy rules.
    pub const AMBIGUITY_ONLY: Policy = Policy {
        targets: Targets::ALL,
        policy_rules: false,
    };

    /// Only the given parsers (say, the Go gateway and the Starlette app
    /// behind it), no policy rules.
    pub const fn targets(targets: Targets) -> Policy {
        Policy {
            targets,
            policy_rules: false,
        }
    }

    fn applies(&self, r: Rule) -> bool {
        let i = r.info();
        i.framing
            || (i.split == "policy" && self.policy_rules)
            || i.protects.intersects(self.targets)
    }
}

impl Default for Policy {
    fn default() -> Self {
        Policy::STRICT
    }
}

/// A verified body: its parts in order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Form {
    /// The boundary from the Content-Type header.
    pub boundary: String,
    pub parts: Vec<Part>,
}

/// One part of a verified body.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Part {
    /// The `name` parameter of Content-Disposition.
    pub name: String,
    /// The `filename` parameter, if any: the part is a file upload.
    pub filename: Option<String>,
    /// The part's Content-Type header value.
    pub content_type: Option<String>,
    /// The part's header block in the body (without the blank line).
    pub header: Range<usize>,
    /// The part's content in the body.
    pub data: Range<usize>,
}

impl Part {
    /// Whether the part is a file upload (it has a `filename` parameter).
    pub fn is_file(&self) -> bool {
        self.filename.is_some()
    }

    /// The media type essence of the Content-Type, lowercased
    /// (`image/png` for `Image/PNG; x=y`).
    pub fn essence(&self) -> Option<String> {
        let t = self.content_type.as_deref()?;
        let e = t.split(';').next().unwrap_or("").trim();
        Some(e.to_ascii_lowercase())
    }
}

impl Form {
    /// A part's content.
    pub fn data<'a>(&self, body: &'a [u8], part: &Part) -> &'a [u8] {
        &body[part.data.clone()]
    }
    /// The first part with this name.
    pub fn get(&self, name: &str) -> Option<&Part> {
        self.parts.iter().find(|p| p.name == name)
    }
}

/// Why a body was rejected.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rejection {
    pub rule: Rule,
    /// Byte offset: into the Content-Type header for C rules, into the body otherwise.
    pub offset: usize,
    /// The part, counted from 0, when the problem is inside one.
    pub part: Option<usize>,
}

impl fmt::Display for Rejection {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.rule, self.rule.info().what)?;
        match self.part {
            Some(p) => write!(f, " (part {p}, byte {})", self.offset),
            None if self.rule.code().starts_with('C') => {
                write!(f, " (Content-Type byte {})", self.offset)
            }
            None => write!(f, " (byte {})", self.offset),
        }
    }
}

#[cfg(feature = "std")]
impl std::error::Error for Rejection {}

/// Every finding for one body.
#[derive(Clone, Debug)]
pub struct Diagnosis {
    /// The parts, or the framing rule that left multiguard without a reading.
    pub form: Result<Form, Rejection>,
    /// Semantic and policy findings in body order (empty when framing failed).
    pub findings: Vec<Rejection>,
}

/// Parses `body` under the request's `content_type` and reports everything
/// found, whatever the policy.
pub fn diagnose(content_type: &[u8], body: &[u8]) -> Diagnosis {
    let mut findings = Vec::new();
    let form = parse::parse(content_type, body, &mut findings);
    if form.is_err() {
        findings.clear();
    }
    Diagnosis { form, findings }
}

/// [`verify_with`] under [`Policy::STRICT`].
pub fn verify(content_type: &[u8], body: &[u8]) -> Result<Form, Rejection> {
    verify_with(content_type, body, &Policy::STRICT)
}

/// Accepts `body` (sent with the request header `Content-Type: content_type`)
/// when every target parser reads it as the returned list of parts.
pub fn verify_with(content_type: &[u8], body: &[u8], policy: &Policy) -> Result<Form, Rejection> {
    let d = diagnose(content_type, body);
    let form = d.form?;
    match d.findings.into_iter().find(|r| policy.applies(r.rule)) {
        Some(r) => Err(r),
        None => Ok(form),
    }
}

/// The boundary of a `multipart/form-data` Content-Type, under the same
/// strict rules [`verify`] applies (C01 to C04).
pub fn boundary(content_type: &[u8]) -> Result<&str, Rejection> {
    let r = parse::boundary(content_type)?;
    Ok(core::str::from_utf8(&content_type[r]).unwrap_or_default())
}
