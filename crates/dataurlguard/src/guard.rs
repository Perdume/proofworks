//! Confusion detection and canonical re-encoding.
//!
//! [`check`] decodes a data: URL the way browsers do and the way each
//! modelled backend does, and reports every disagreement. [`canonical`]
//! re-encodes a data: URL so that all of them (and Chromium, Bun, Node's
//! fetch and jsdom, checked by the oracle record) decode the same type,
//! charset and bytes.

use alloc::string::String;
use alloc::vec::Vec;

use crate::base64;
use crate::mime::{self, MimeType};
use crate::models::{Backend, Decoded};
use crate::percent;
use crate::process::{self, DataUrl, Error};

/// How a backend's reading of a data: URL differs from the browser's.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Kind {
    /// Both load it and the decoded bytes differ: the backend inspects
    /// content the browser never sees, and the browser runs content the
    /// backend never saw.
    Body,
    /// Both load it and the backend reports another `type/subtype` (or none).
    Type { backend: Option<String> },
    /// The browser loads it and the backend rejects it: a scanner that skips
    /// what it cannot parse never inspects it.
    BackendRejects,
    /// The backend loads it and the browser rejects it.
    BrowserRejects,
}

/// One disagreement.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Finding {
    pub backend: Backend,
    pub kind: Kind,
    pub severity: Severity,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Severity {
    Low,
    Medium,
    High,
}

/// Inputs on which Chromium does not follow the WHATWG processor.
///
/// Observed in Chromium 158 against the oracle corpus: every input on which
/// Chromium's `fetch()` loads differently, decodes other bytes, reports
/// another type/subtype or another charset than the WHATWG processor has at
/// least one of these features (`tests/quirks.rs`). Firefox and Safari were
/// not tested.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Quirk {
    /// A tab, LF or CR inside the URL. The URL Standard removes them;
    /// Chromium percent-encodes them, so bytes, the `;base64` marker and the
    /// type can all change (`data:,a%09b` vs `data:,ab`).
    TabOrNewline,
    /// A `/` right after `data:` (`data://text/html,...`, `data:/a/../,x`).
    /// Chromium reads the type from such URLs differently: for
    /// `data://text/html,<b>` it renders `text/html` where the standard gives
    /// `text/plain`.
    Hierarchical,
    /// A `charset` parameter that is repeated or not an HTTP token. Chromium
    /// rejects some of these and reports a different charset for others.
    Charset,
}

/// The [`Quirk`]s of `input`.
pub fn chromium_quirks(input: &str) -> Vec<Quirk> {
    let mut q = Vec::new();
    let t = input.trim_matches(|c: char| c <= ' ');
    if t.contains(['\t', '\n', '\r']) {
        q.push(Quirk::TabOrNewline);
    }
    let after = t.get(5..).unwrap_or("");
    if t.len() >= 5 && t.as_bytes()[..5].eq_ignore_ascii_case(b"data:") && after.starts_with('/') {
        q.push(Quirk::Hierarchical);
    }
    // A plain ';'-split reading of the parameters (no quoted strings), as
    // Chromium does, against the WHATWG MIME type parser.
    let header = after.split(',').next().unwrap_or("");
    let mut charsets: Vec<&str> = Vec::new();
    let mut bad = false;
    for piece in header.split(';').skip(1) {
        let piece = piece.trim_start_matches([' ', '\t']);
        if piece.len() >= 7 && piece.as_bytes()[..7].eq_ignore_ascii_case(b"charset") {
            let rest = piece[7..].trim_start_matches(' ');
            if let Some(v) = rest.strip_prefix('=') {
                let v = v.trim_end_matches(' ');
                bad |= v.is_empty() || !v.chars().all(mime::is_token);
                charsets.push(v);
            }
        }
    }
    let whatwg = process::parse(input).ok();
    let whatwg_cs = whatwg.as_ref().and_then(|d| d.mime_type.charset().map(String::from));
    let naive_cs = charsets.first().map(|v| String::from(*v));
    // Without any "charset" in the type part both fall back to US-ASCII.
    let mentions = header.to_ascii_lowercase().contains("charset");
    let differs = whatwg.is_some() && mentions && naive_cs.as_deref().map(str::to_ascii_lowercase) != whatwg_cs.as_deref().map(str::to_ascii_lowercase);
    if charsets.len() > 1 || bad || differs {
        q.push(Quirk::Charset);
    }
    q
}

/// The result of [`check`].
#[derive(Clone, Debug)]
pub struct Report {
    /// What browsers (the WHATWG data: URL processor) decode.
    pub browser: Result<DataUrl, Error>,
    /// What each modelled backend decodes, in [`Backend::ALL`] order.
    pub backends: Vec<(Backend, Result<Decoded, &'static str>)>,
    /// Every disagreement with the browser, most severe first.
    pub findings: Vec<Finding>,
    /// Whether the input is already in canonical form (see [`canonical`]).
    pub canonical: bool,
    /// Features on which Chromium departs from the standard (see [`Quirk`]).
    pub chromium_quirks: Vec<Quirk>,
}

impl Quirk {
    pub const fn severity(self) -> Severity {
        match self {
            Quirk::Hierarchical => Severity::High,
            Quirk::TabOrNewline | Quirk::Charset => Severity::Medium,
        }
    }
    pub const fn name(self) -> &'static str {
        match self {
            Quirk::TabOrNewline => "tab-or-newline",
            Quirk::Hierarchical => "hierarchical",
            Quirk::Charset => "charset",
        }
    }
}

impl Report {
    /// The highest severity among the findings and Chromium quirks.
    pub fn max_severity(&self) -> Option<Severity> {
        self.findings.iter().map(|f| f.severity).chain(self.chromium_quirks.iter().map(|q| q.severity())).max()
    }
}

/// Types a browser renders or executes as active content.
pub fn is_active_type(essence: &str) -> bool {
    matches!(
        essence,
        "text/html"
            | "application/xhtml+xml"
            | "image/svg+xml"
            | "text/xml"
            | "application/xml"
            | "text/xsl"
            | "text/javascript"
            | "application/javascript"
            | "application/x-javascript"
            | "application/ecmascript"
            | "text/ecmascript"
            | "module"
    ) || essence.ends_with("+xml")
}

/// Same as [`check`]; named to match `urlguard::analyze` and `mimeguard::analyze`.
pub fn analyze(input: &str) -> Report {
    check(input)
}

/// Decode `input` as a browser and as every modelled backend; report the
/// differences.
pub fn check(input: &str) -> Report {
    let browser = process::parse(input);
    let backends: Vec<_> = Backend::ALL.iter().map(|&b| (b, b.decode(input))).collect();
    let mut findings = Vec::new();
    for (b, r) in &backends {
        match (&browser, r) {
            (Err(_), Err(_)) => {}
            (Err(_), Ok(_)) => findings.push(Finding { backend: *b, kind: Kind::BrowserRejects, severity: Severity::Low }),
            (Ok(_), Err(_)) => findings.push(Finding { backend: *b, kind: Kind::BackendRejects, severity: Severity::Medium }),
            (Ok(w), Ok(d)) => {
                let we = w.mime_type.essence();
                if d.body != w.body {
                    findings.push(Finding { backend: *b, kind: Kind::Body, severity: Severity::High });
                }
                let de = d.essence();
                if de.as_deref() != Some(we.as_str()) {
                    let severity = if is_active_type(&we) || de.as_deref().is_some_and(is_active_type) {
                        Severity::High
                    } else if de.is_none() {
                        Severity::Low
                    } else {
                        Severity::Medium
                    };
                    findings.push(Finding { backend: *b, kind: Kind::Type { backend: de }, severity });
                }
            }
        }
    }
    findings.sort_by_key(|f| core::cmp::Reverse(f.severity));
    let canonical = match &browser {
        Ok(d) => canonicalize(d, Encoding::Base64).as_deref() == Some(input) || canonicalize(d, Encoding::Percent).as_deref() == Some(input),
        Err(_) => false,
    };
    let chromium_quirks = chromium_quirks(input);
    Report { browser, backends, findings, canonical, chromium_quirks }
}

/// Body encoding of a canonical data: URL.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Encoding {
    /// `;base64,` and RFC 4648 base64 with padding. Always available.
    Base64,
    /// Every byte outside `A-Z a-z 0-9 - . _ ~` as `%XX`. Only for bodies
    /// that are valid UTF-8 (axios decodes them with `decodeURIComponent`).
    Percent,
}

/// The canonical form of a decoded data: URL, or `None` when `Percent` is
/// asked for a body that is not UTF-8.
///
/// `data:` + type/subtype + (`;charset=` + value, when the charset is an
/// HTTP token) + (`;base64`) + `,` + body. Other parameters are dropped:
/// implementations disagree on their order, quoting and duplicates.
pub fn canonicalize(d: &DataUrl, enc: Encoding) -> Option<String> {
    let mut out = String::from("data:");
    out.push_str(&canonical_type(&d.mime_type));
    match enc {
        Encoding::Base64 => {
            out.push_str(";base64,");
            out.push_str(&base64::encode(&d.body));
        }
        Encoding::Percent => {
            core::str::from_utf8(&d.body).ok()?;
            out.push(',');
            out.push_str(&percent::encode_strict(&d.body));
        }
    }
    Some(out)
}

/// The type part of the canonical form.
pub fn canonical_type(m: &MimeType) -> String {
    let mut t = m.essence();
    if let Some(cs) = m.charset() {
        if !cs.is_empty() && cs.chars().all(mime::is_token) {
            t.push_str(";charset=");
            t.push_str(cs);
        }
    }
    t
}

/// Parameters that [`canonicalize`] drops.
pub fn dropped_parameters(m: &MimeType) -> Vec<&(String, String)> {
    let keep = canonical_type(m);
    m.parameters.iter().filter(|(n, _)| !(n == "charset" && keep.contains(";charset="))).collect()
}

/// Parse `input` as a browser does and return its canonical form: base64
/// unless the body is printable ASCII text, then percent-encoded.
pub fn canonical(input: &str) -> Result<String, Error> {
    let d = process::parse(input)?;
    let printable = d.body.iter().all(|&b| (0x20..0x7F).contains(&b) || matches!(b, b'\t' | b'\n' | b'\r'));
    let enc = if printable { Encoding::Percent } else { Encoding::Base64 };
    Ok(canonicalize(&d, enc).unwrap_or_else(|| canonicalize(&d, Encoding::Base64).unwrap()))
}
