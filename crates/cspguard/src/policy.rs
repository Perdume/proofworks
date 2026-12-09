//! Policies: parsing `Content-Security-Policy` header values and `<meta>`
//! content the way Chromium does.
//!
//! - A header value is split on `,` into several policies (RFC 9110 list
//!   folding). Chromium splits `<meta>` content on `,` too, which the HTML and
//!   CSP specifications do not.
//! - Each policy is split on `;`; the directive name is the text up to the
//!   first whitespace, matched case-insensitively.
//! - A name with characters other than `A-Z a-z 0-9 -`, an unknown name, a
//!   repeated name, a value with characters outside printable ASCII, and
//!   directives that the delivery or disposition does not support are each
//!   dropped with a console message ([`Diagnostic`]). A repeated name is
//!   dropped even when the first one was dropped for its value, so
//!   `script-src é; script-src 'none'` has no `script-src` at all.
use alloc::string::{String, ToString};
use alloc::vec::Vec;
use core::fmt;

use crate::directive::DirectiveName;
use crate::source::{SourceList, is_csp_ws, parse_source_list};

/// Whether a policy blocks or only reports.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Disposition {
    /// `Content-Security-Policy` or `<meta>`.
    Enforce,
    /// `Content-Security-Policy-Report-Only`.
    Report,
}

/// How the policy reached the document.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Delivery {
    /// An HTTP response header.
    Header,
    /// A `<meta http-equiv="Content-Security-Policy">` element.
    Meta,
}

/// The parsed value of a directive.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Value {
    /// A source list (fetch directives, `base-uri`, `form-action`,
    /// `frame-ancestors`).
    Sources(SourceList),
    /// Any other directive: its whitespace-separated tokens.
    Tokens(Vec<String>),
}

/// One directive that Chromium kept.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Directive {
    /// The directive.
    pub name: DirectiveName,
    /// The value as written (whitespace-trimmed).
    pub raw_value: String,
    /// The parsed value.
    pub value: Value,
}

impl Directive {
    /// The source list, for directives that take one.
    pub fn sources(&self) -> Option<&SourceList> {
        match &self.value {
            Value::Sources(s) => Some(s),
            Value::Tokens(_) => None,
        }
    }
}

/// A console message Chromium prints while parsing a policy.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Diagnostic {
    /// What happened.
    pub kind: DiagnosticKind,
    /// The directive it concerns, if any.
    pub directive: Option<String>,
    /// The name or token it concerns.
    pub text: String,
}

/// Kinds of [`Diagnostic`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DiagnosticKind {
    /// The directive name has characters other than `A-Z a-z 0-9 -`; dropped.
    InvalidDirectiveName,
    /// Unknown directive name; dropped.
    UnknownDirective,
    /// The directive appeared before in this policy; dropped.
    DuplicateDirective,
    /// The value has characters outside printable ASCII; the directive is dropped.
    InvalidValueCharacters,
    /// Not supported in report-only policies (`sandbox`,
    /// `upgrade-insecure-requests`); dropped.
    NotInReportOnly,
    /// Not supported in `<meta>` (`frame-ancestors`, `report-uri`, `sandbox`); dropped.
    NotInMeta,
    /// A source expression that is a directive name: probably a missing `;`.
    SourceLooksLikeDirective,
    /// A token that is not a valid source expression; dropped.
    InvalidSource,
    /// A source path with `?` or `#`: the rest is ignored.
    PathQueryOrFragment,
    /// `'none'` together with other expressions: `'none'` is ignored.
    NoneWithOthers,
    /// A keyword this directive does not take; dropped.
    KeywordNotHere,
    /// `frame-ancestors` takes only host-sources, scheme-sources, `'self'` and `'none'`.
    NotForFrameAncestors,
    /// A directive that takes no value was given one; the value is ignored.
    ValueIgnored,
}

impl DiagnosticKind {
    /// A stable kebab-case name (also the lint code).
    pub fn code(self) -> &'static str {
        match self {
            DiagnosticKind::InvalidDirectiveName => "invalid-directive-name",
            DiagnosticKind::UnknownDirective => "unknown-directive",
            DiagnosticKind::DuplicateDirective => "duplicate-directive",
            DiagnosticKind::InvalidValueCharacters => "invalid-value-characters",
            DiagnosticKind::NotInReportOnly => "ignored-in-report-only",
            DiagnosticKind::NotInMeta => "ignored-in-meta",
            DiagnosticKind::SourceLooksLikeDirective => "missing-semicolon",
            DiagnosticKind::InvalidSource => "invalid-source",
            DiagnosticKind::PathQueryOrFragment => "path-query-ignored",
            DiagnosticKind::NoneWithOthers => "none-with-others",
            DiagnosticKind::KeywordNotHere => "keyword-not-here",
            DiagnosticKind::NotForFrameAncestors => "frame-ancestors-keyword",
            DiagnosticKind::ValueIgnored => "value-ignored",
        }
    }
}

impl fmt::Display for Diagnostic {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let d = self.directive.as_deref().unwrap_or("");
        let t = &self.text;
        match self.kind {
            DiagnosticKind::InvalidDirectiveName => {
                write!(f, "directive name '{t}' has characters other than A-Z a-z 0-9 '-'; ignored")
            }
            DiagnosticKind::UnknownDirective => match crate::directive::retired_name_note(t) {
                Some(note) => write!(f, "unrecognized directive '{t}' ({note}); ignored"),
                None => write!(f, "unrecognized directive '{t}'; ignored"),
            },
            DiagnosticKind::DuplicateDirective => {
                write!(f, "duplicate directive '{t}'; the first one wins, this one is ignored")
            }
            DiagnosticKind::InvalidValueCharacters => write!(
                f,
                "the value of '{d}' has characters outside printable ASCII (Punycode hosts, percent-encode paths); the whole directive is ignored"
            ),
            DiagnosticKind::NotInReportOnly => write!(f, "'{t}' is ignored in a report-only policy"),
            DiagnosticKind::NotInMeta => write!(f, "'{t}' is ignored when delivered in a <meta> element"),
            DiagnosticKind::SourceLooksLikeDirective => {
                write!(f, "'{d}' contains '{t}' as a source expression; a ';' is probably missing")
            }
            DiagnosticKind::InvalidSource => write!(f, "'{d}' contains an invalid source '{t}'; it is ignored"),
            DiagnosticKind::PathQueryOrFragment => {
                write!(f, "'{d}' source path '{t}' has a query or fragment; that part is ignored")
            }
            DiagnosticKind::NoneWithOthers => {
                write!(f, "'{d}' has 'none' alongside other source expressions; 'none' is ignored")
            }
            DiagnosticKind::KeywordNotHere => write!(f, "'{d}' does not take {t}; it is ignored"),
            DiagnosticKind::NotForFrameAncestors => {
                write!(f, "frame-ancestors does not take '{t}' (only sources, 'self' and 'none'); it is ignored")
            }
            DiagnosticKind::ValueIgnored => write!(f, "'{d}' takes no value; '{t}' is ignored"),
        }
    }
}

/// A parsed policy.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Policy {
    /// The serialized policy (one comma-separated piece of a header value).
    pub text: String,
    /// Enforce or report.
    pub disposition: Disposition,
    /// Header or `<meta>`.
    pub delivery: Delivery,
    /// The directives Chromium kept, in order.
    pub directives: Vec<Directive>,
    /// Console messages from parsing.
    pub diagnostics: Vec<Diagnostic>,
}

/// Split on `sep`, trim CSP whitespace, drop empty pieces (Chromium's
/// `SplitAndTrim`).
fn split_and_trim(s: &str, sep: char) -> impl Iterator<Item = &str> {
    s.split(sep).map(|p| p.trim_matches(is_csp_ws)).filter(|p| !p.is_empty())
}

fn is_name_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '-'
}

fn is_value_char(c: char) -> bool {
    is_csp_ws(c) || ((' '..='~').contains(&c) && c != ',' && c != ';')
}

impl Policy {
    /// Parse one serialized policy (no comma splitting).
    pub fn parse(serialized: &str, disposition: Disposition, delivery: Delivery) -> Policy {
        let mut p = Policy {
            text: serialized.to_string(),
            disposition,
            delivery,
            directives: Vec::new(),
            diagnostics: Vec::new(),
        };
        let mut seen: Vec<DirectiveName> = Vec::new();
        for token in split_and_trim(serialized, ';') {
            let (name, value) = match token.find(is_csp_ws) {
                Some(k) => (&token[..k], token[k + 1..].trim_matches(is_csp_ws)),
                None => (token, ""),
            };
            let mut push = |kind: DiagnosticKind, directive: Option<&str>, text: &str| {
                p.diagnostics.push(Diagnostic {
                    kind,
                    directive: directive.map(|d| d.to_string()),
                    text: text.to_string(),
                })
            };
            if !name.chars().all(is_name_char) {
                push(DiagnosticKind::InvalidDirectiveName, None, name);
                continue;
            }
            let Some(d) = DirectiveName::parse(name) else {
                push(DiagnosticKind::UnknownDirective, None, name);
                continue;
            };
            if seen.contains(&d) {
                push(DiagnosticKind::DuplicateDirective, Some(d.as_str()), name);
                continue;
            }
            seen.push(d);
            if !value.chars().all(is_value_char) {
                push(DiagnosticKind::InvalidValueCharacters, Some(d.as_str()), value);
                continue;
            }
            if disposition == Disposition::Report && !d.supported_in_report_only() {
                push(DiagnosticKind::NotInReportOnly, Some(d.as_str()), d.as_str());
                continue;
            }
            if delivery == Delivery::Meta && !d.supported_in_meta() {
                push(DiagnosticKind::NotInMeta, Some(d.as_str()), d.as_str());
                continue;
            }
            let parsed = if d.takes_source_list() {
                Value::Sources(parse_source_list(d, value, &mut p.diagnostics))
            } else {
                if matches!(d, DirectiveName::UpgradeInsecureRequests | DirectiveName::BlockAllMixedContent)
                    && !value.is_empty()
                {
                    push(DiagnosticKind::ValueIgnored, Some(d.as_str()), value);
                }
                Value::Tokens(value.split(is_csp_ws).filter(|t| !t.is_empty()).map(|t| t.to_string()).collect())
            };
            p.directives.push(Directive { name: d, raw_value: value.to_string(), value: parsed });
        }
        p
    }

    /// The directive with this name, if the policy kept one.
    pub fn get(&self, name: DirectiveName) -> Option<&Directive> {
        self.directives.iter().find(|d| d.name == name)
    }

    /// The source list of the directive with this name.
    pub fn sources(&self, name: DirectiveName) -> Option<&SourceList> {
        self.get(name).and_then(Directive::sources)
    }

    /// The directive Chromium consults for a check whose effective directive
    /// is `effective`: the first present one of its fallback chain.
    pub fn operative(&self, effective: DirectiveName) -> Option<(DirectiveName, &SourceList)> {
        effective.fallback_chain().find_map(|d| self.sources(d).map(|s| (d, s)))
    }

    /// Whether this policy upgrades insecure requests.
    pub fn upgrades_insecure_requests(&self) -> bool {
        self.get(DirectiveName::UpgradeInsecureRequests).is_some()
    }

    /// The `"name value"` text Chromium shows for a directive in messages.
    pub fn directive_text(&self, name: DirectiveName) -> String {
        match self.get(name) {
            Some(d) if d.raw_value.is_empty() => d.name.as_str().to_string(),
            Some(d) => alloc::format!("{} {}", d.name.as_str(), d.raw_value),
            None => name.as_str().to_string(),
        }
    }
}

/// Parse a `Content-Security-Policy` (or `-Report-Only`) header value: one
/// policy per comma-separated piece.
pub fn parse_header(value: &str, disposition: Disposition) -> Vec<Policy> {
    split_and_trim(value, ',').map(|s| Policy::parse(s, disposition, Delivery::Header)).collect()
}

/// Parse the `content` of a `<meta http-equiv="Content-Security-Policy">`
/// element. Chromium splits it on commas like a header.
pub fn parse_meta(content: &str) -> Vec<Policy> {
    split_and_trim(content, ',').map(|s| Policy::parse(s, Disposition::Enforce, Delivery::Meta)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn directives() {
        let p = Policy::parse(
            "Script-SRC 'self'; script-src 'none'; img-src * ; x-y z; bad_name a; frame-ancestors 'none'",
            Disposition::Enforce,
            Delivery::Meta,
        );
        let names: Vec<_> = p.directives.iter().map(|d| d.name).collect();
        assert_eq!(names, [DirectiveName::ScriptSrc, DirectiveName::ImgSrc]);
        let kinds: Vec<_> = p.diagnostics.iter().map(|d| d.kind).collect();
        assert_eq!(
            kinds,
            [
                DiagnosticKind::DuplicateDirective,
                DiagnosticKind::UnknownDirective,
                DiagnosticKind::InvalidDirectiveName,
                DiagnosticKind::NotInMeta
            ]
        );
        assert!(p.sources(DirectiveName::ScriptSrc).unwrap().allow_self);
    }

    #[test]
    fn dropped_first_still_blocks_duplicate() {
        let p = Policy::parse("script-src \u{e9}.test; script-src 'none'", Disposition::Enforce, Delivery::Header);
        assert!(p.get(DirectiveName::ScriptSrc).is_none());
    }

    #[test]
    fn commas() {
        let ps = parse_header(" img-src 'none' ,, script-src 'self',", Disposition::Enforce);
        assert_eq!(ps.len(), 2);
        assert_eq!(ps[1].text, "script-src 'self'");
        assert_eq!(parse_meta("a, b").len(), 2);
    }
}
