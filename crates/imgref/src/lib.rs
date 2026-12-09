//! `imgref` — a zero-dependency **container image reference** parser that
//! produces the `distribution/reference`-canonical form and flags references
//! that the three dominant reference implementations resolve *differently*.
//!
//! Every CI pipeline, Kubernetes admission controller, SBOM/scanner and
//! registry client parses strings like `nginx`, `ghcr.io/o/r:1.2@sha256:…`.
//! The three canonical implementations disagree (research/round23):
//!
//! | input                     | distribution / containerd      | go-containerregistry             |
//! |---------------------------|--------------------------------|----------------------------------|
//! | `nginx`                   | `docker.io/library/nginx:latest` | `index.docker.io/library/nginx:latest` |
//! | `nginx:1.2@sha256:…`      | keeps `:1.2` (distribution)    | drops the tag                    |
//! | `MyReg/nginx`             | `MyReg/nginx:latest` (host)    | **rejected**                     |
//! | `a..b/nginx`, `-a/img`    | **rejected**                   | accepted                         |
//!
//! `containerd` also **drops the tag** when a digest is present. These splits
//! cause real "which image did we actually pull / scan / sign?" mismatches.
//!
//! [`normalize`] returns the one canonical answer (distribution semantics:
//! `docker.io`, implied `library/`, default `:latest`); [`hazards`] says why a
//! reference is risky to pass between tools.
//!
//! ```
//! let r = imgref::normalize("nginx:1.25").unwrap();
//! assert_eq!(r.canonical(), "docker.io/library/nginx:1.25");
//! assert!(imgref::is_divergent("nginx:1.25")); // docker.io vs index.docker.io
//! ```

#![no_std]
#![forbid(unsafe_code)]

extern crate alloc;

use alloc::borrow::ToOwned;
use alloc::string::String;
use alloc::vec::Vec;

/// Canonical Docker Hub domain used by distribution and containerd.
pub const DOCKER_IO: &str = "docker.io";
/// Domain go-containerregistry emits for the same Docker Hub references.
pub const INDEX_DOCKER_IO: &str = "index.docker.io";

/// Why a reference could not be parsed as a canonical image reference.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ImgError {
    /// Empty input.
    Empty,
    /// The remote name (path) is empty or malformed.
    InvalidPath,
    /// The registry host (or its port) is malformed.
    InvalidDomain,
    /// The tag does not match `[A-Za-z0-9_][A-Za-z0-9_.-]{0,127}`.
    InvalidTag,
    /// The digest is not `sha256|sha384|sha512:<lowercase-hex of the right length>`.
    InvalidDigest,
}

/// A parsed, canonicalized image reference (distribution/reference semantics).
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Reference {
    /// Registry host, e.g. `docker.io`, `ghcr.io`, `localhost:5000`.
    pub domain: String,
    /// Remote name / repository path, e.g. `library/nginx`, `owner/repo`.
    pub path: String,
    /// Tag, if any (after [`normalize`] fills the default, `latest` when the
    /// reference carries neither a tag nor a digest).
    pub tag: Option<String>,
    /// Digest, if any, e.g. `sha256:<64 hex>`.
    pub digest: Option<String>,
    /// True when no registry was written in the input and the domain defaulted
    /// to Docker Hub (the `company/app` → `docker.io/company/app` footgun).
    pub implied_registry: bool,
}

impl Reference {
    /// The canonical string: `domain/path[:tag][@digest]`.
    pub fn canonical(&self) -> String {
        let mut s = String::with_capacity(self.domain.len() + self.path.len() + 16);
        s.push_str(&self.domain);
        s.push('/');
        s.push_str(&self.path);
        if let Some(t) = &self.tag {
            s.push(':');
            s.push_str(t);
        }
        if let Some(d) = &self.digest {
            s.push('@');
            s.push_str(d);
        }
        s
    }
}

/// A way in which the three reference implementations disagree about a
/// reference that `distribution` accepts (plus the implied-registry footgun).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Hazard {
    /// No registry was written; the domain silently defaulted to Docker Hub.
    /// `company/app` resolves to `docker.io/company/app`, never a private
    /// registry. Parsers agree on this, but it is rarely what the author meant.
    ImpliedRegistry,
    /// The reference resolves to Docker Hub, which distribution and containerd
    /// render as `docker.io` but go-containerregistry renders as
    /// `index.docker.io` — a domain-string mismatch across tools.
    DockerHubRegistry,
    /// The first component is a dot-less host containing uppercase letters.
    /// distribution and containerd accept it as a registry host;
    /// go-containerregistry rejects the reference.
    UppercaseRegistry,
    /// Both a tag and a digest are present. distribution keeps the tag;
    /// containerd and go-containerregistry drop it.
    TagAndDigest,
}

impl Hazard {
    /// Whether this hazard is an observable cross-tool *divergence* (as opposed
    /// to the advisory [`Hazard::ImpliedRegistry`], on which the parsers agree).
    pub fn is_divergence(self) -> bool {
        !matches!(self, Hazard::ImpliedRegistry)
    }
}

const fn is_lower_alnum(b: u8) -> bool {
    b.is_ascii_lowercase() || b.is_ascii_digit()
}

/// One path component: `[a-z0-9]+((\.|_|__|-+)[a-z0-9]+)*` — lowercase only,
/// separators are a single `.`, one or two `_`, or a run of `-`, each of which
/// must sit between alphanumerics.
fn valid_path_component(c: &[u8]) -> bool {
    let n = c.len();
    if n == 0 || !is_lower_alnum(c[0]) {
        return false;
    }
    let mut i = 0;
    while i < n {
        // alphanumeric run
        while i < n && is_lower_alnum(c[i]) {
            i += 1;
        }
        if i == n {
            return true;
        }
        // separator
        match c[i] {
            b'.' => i += 1,
            b'_' => {
                i += 1;
                if i < n && c[i] == b'_' {
                    i += 1;
                }
            }
            b'-' => {
                while i < n && c[i] == b'-' {
                    i += 1;
                }
            }
            _ => return false,
        }
        // a separator must be followed by an alphanumeric
        if i >= n || !is_lower_alnum(c[i]) {
            return false;
        }
    }
    true
}

fn valid_path(path: &str) -> bool {
    if path.is_empty() {
        return false;
    }
    path.split('/').all(|c| valid_path_component(c.as_bytes()))
}

/// One domain label: `[A-Za-z0-9]([A-Za-z0-9-]*[A-Za-z0-9])?` (uppercase
/// allowed, no leading/trailing hyphen, no underscore).
fn valid_domain_label(l: &[u8]) -> bool {
    let n = l.len();
    if n == 0 {
        return false;
    }
    let alnum = |b: u8| b.is_ascii_alphanumeric();
    if !alnum(l[0]) || !alnum(l[n - 1]) {
        return false;
    }
    l.iter().all(|&b| alnum(b) || b == b'-')
}

/// Registry host plus optional `:port`. Handles bracketed IPv6 minimally.
fn valid_domain(d: &str) -> bool {
    if d.is_empty() {
        return false;
    }
    let b = d.as_bytes();
    if b[0] == b'[' {
        // [IPv6](:port)?
        let Some(close) = d.find(']') else {
            return false;
        };
        let inner = &d[1..close];
        if inner.is_empty() || !inner.bytes().all(|c| c.is_ascii_hexdigit() || c == b':') {
            return false;
        }
        let rest = &d[close + 1..];
        return rest.is_empty() || (rest.as_bytes()[0] == b':' && is_port(&rest[1..]));
    }
    // host(:port)?  — host has no ':', so the first ':' starts the port.
    let (host, port) = match d.find(':') {
        Some(i) => (&d[..i], Some(&d[i + 1..])),
        None => (d, None),
    };
    if !host.split('.').all(|l| valid_domain_label(l.as_bytes())) {
        return false;
    }
    match port {
        None => true,
        Some(p) => is_port(p),
    }
}

fn is_port(p: &str) -> bool {
    !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit())
}

/// Tag grammar: `[A-Za-z0-9_][A-Za-z0-9_.-]{0,127}`.
fn valid_tag(t: &str) -> bool {
    let b = t.as_bytes();
    if b.is_empty() || b.len() > 128 {
        return false;
    }
    let head = b[0];
    if !(head.is_ascii_alphanumeric() || head == b'_') {
        return false;
    }
    b.iter()
        .all(|&c| c.is_ascii_alphanumeric() || c == b'_' || c == b'.' || c == b'-')
}

/// Digest grammar restricted to the registered algorithms distribution accepts.
fn valid_digest(d: &str) -> bool {
    let Some((algo, hex)) = d.split_once(':') else {
        return false;
    };
    let want = match algo {
        "sha256" => 64,
        "sha384" => 96,
        "sha512" => 128,
        _ => return false,
    };
    hex.len() == want && hex.bytes().all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
}

/// Replicates distribution/reference `splitDockerDomain`: decide whether the
/// first `/`-separated component is a registry host, and apply Docker Hub
/// defaulting (`docker.io`, `index.docker.io` → `docker.io`, implied `library/`).
/// Returns `(domain, remainder, implied_registry)`.
fn split_docker_domain(name: &str) -> (String, String, bool) {
    let (mut domain, mut remainder, implied) = match name.find('/') {
        // first component is a registry host iff it has `.` or `:`, is
        // `localhost`, or contains uppercase (a path component can't).
        Some(i)
            if name[..i].contains(['.', ':'])
                || &name[..i] == "localhost"
                || name[..i].bytes().any(|b| b.is_ascii_uppercase()) =>
        {
            (name[..i].to_owned(), name[i + 1..].to_owned(), false)
        }
        _ => (DOCKER_IO.to_owned(), name.to_owned(), true),
    };
    if domain == INDEX_DOCKER_IO {
        domain = DOCKER_IO.to_owned();
    }
    if domain == DOCKER_IO && !remainder.contains('/') {
        let mut lib = String::from("library/");
        lib.push_str(&remainder);
        remainder = lib;
    }
    (domain, remainder, implied)
}

/// Parse and canonicalize an image reference with `distribution/reference`
/// semantics (`ParseNormalizedNamed` + `TagNameOnly`): the result's `domain`,
/// implied `library/`, and default `:latest` match what the docker CLI and
/// the OCI registry client use.
pub fn normalize(input: &str) -> Result<Reference, ImgError> {
    if input.is_empty() {
        return Err(ImgError::Empty);
    }
    let (domain, remainder, implied_registry) = split_docker_domain(input);
    if !valid_domain(&domain) {
        return Err(ImgError::InvalidDomain);
    }

    // Split off the digest (first '@'), then the tag (last ':' after the last '/').
    let (name_tag, digest) = match remainder.split_once('@') {
        Some((nt, dg)) => {
            if !valid_digest(dg) {
                return Err(ImgError::InvalidDigest);
            }
            (nt, Some(dg.to_owned()))
        }
        None => (remainder.as_str(), None),
    };

    let last_slash = name_tag.rfind('/').map(|i| i + 1).unwrap_or(0);
    let (path, tag) = match name_tag[last_slash..].rfind(':') {
        Some(rel) => {
            let at = last_slash + rel;
            let t = &name_tag[at + 1..];
            if !valid_tag(t) {
                return Err(ImgError::InvalidTag);
            }
            (&name_tag[..at], Some(t.to_owned()))
        }
        None => (name_tag, None),
    };

    if !valid_path(path) {
        return Err(ImgError::InvalidPath);
    }

    // TagNameOnly: default to :latest only when there is neither tag nor digest.
    let tag = match (tag, &digest) {
        (None, None) => Some("latest".to_owned()),
        (other, _) => other,
    };

    Ok(Reference {
        domain,
        path: path.to_owned(),
        tag,
        digest,
        implied_registry,
    })
}

/// Flags the ways the three reference implementations disagree about `input`
/// (plus the implied-registry footgun). Empty when `input` is not a reference
/// that `distribution` accepts, or when all three tools agree.
///
/// Invariant (verified against the real reference parsers, research/round23):
/// for every `input` that [`normalize`] accepts, `hazards` contains a
/// [`Hazard::is_divergence`] variant **iff** containerd's or
/// go-containerregistry's canonical form differs from distribution's.
pub fn hazards(input: &str) -> Vec<Hazard> {
    let Ok(r) = normalize(input) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    if r.implied_registry {
        out.push(Hazard::ImpliedRegistry);
    }
    if r.domain == DOCKER_IO {
        out.push(Hazard::DockerHubRegistry);
    }
    // Dot-less host carrying uppercase: distribution accepts as a registry,
    // go-containerregistry rejects.
    if !r.domain.contains('.')
        && r.domain.bytes().any(|b| b.is_ascii_uppercase())
    {
        out.push(Hazard::UppercaseRegistry);
    }
    if r.tag.is_some() && r.digest.is_some() {
        out.push(Hazard::TagAndDigest);
    }
    out
}

/// Whether the three reference implementations disagree about `input` (ignoring
/// the advisory [`Hazard::ImpliedRegistry`]).
pub fn is_divergent(input: &str) -> bool {
    hazards(input).iter().any(|h| h.is_divergence())
}
