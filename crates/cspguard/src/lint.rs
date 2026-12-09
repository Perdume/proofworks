//! Lint: expressions and directives that do nothing, or not what they seem to.
//!
//! Every finding is backed by the parser or the decision code of this crate:
//! a `Warning` is something Chromium ignores or that can never match, an
//! `Info` is a rule that often surprises (what `default-src` does not cover,
//! report-only policies that report nowhere).
use alloc::string::{String, ToString};
use alloc::vec::Vec;
use core::fmt;

use crate::directive::DirectiveName;
use crate::hash::Algorithm;
use crate::policy::{DiagnosticKind, Disposition, Policy, Value};
use crate::source::{Keyword, SourceList, TokenKind};

/// How serious a finding is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Severity {
    /// A rule worth knowing.
    Info,
    /// Ignored by the browser, can never match, or does not do what it says.
    Warning,
}

/// One lint finding.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Finding {
    /// Severity.
    pub severity: Severity,
    /// A stable kebab-case identifier.
    pub code: &'static str,
    /// Index of the policy.
    pub policy: usize,
    /// The directive concerned.
    pub directive: Option<String>,
    /// The explanation.
    pub message: String,
}

impl fmt::Display for Finding {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let sev = match self.severity {
            Severity::Warning => "warning",
            Severity::Info => "info",
        };
        write!(f, "{sev}[{}]: {}", self.code, self.message)
    }
}

struct Out<'a> {
    findings: &'a mut Vec<Finding>,
    policy: usize,
}

impl Out<'_> {
    fn push(&mut self, severity: Severity, code: &'static str, directive: Option<DirectiveName>, message: String) {
        self.findings.push(Finding {
            severity,
            code,
            policy: self.policy,
            directive: directive.map(|d| d.as_str().to_string()),
            message,
        });
    }
    fn warn(&mut self, code: &'static str, d: DirectiveName, message: String) {
        self.push(Severity::Warning, code, Some(d), message);
    }
    fn info(&mut self, code: &'static str, d: Option<DirectiveName>, message: String) {
        self.push(Severity::Info, code, d, message);
    }
}

fn edit_distance(a: &str, b: &str) -> usize {
    let a: Vec<char> = a.chars().collect();
    let b: Vec<char> = b.chars().collect();
    let mut prev: Vec<usize> = (0..=b.len()).collect();
    for i in 1..=a.len() {
        let mut cur = alloc::vec![i; b.len() + 1];
        for j in 1..=b.len() {
            let cost = usize::from(a[i - 1] != b[j - 1]);
            cur[j] = (prev[j] + 1).min(cur[j - 1] + 1).min(prev[j - 1] + cost);
        }
        prev = cur;
    }
    prev[b.len()]
}

fn closest_directive(name: &str) -> Option<&'static str> {
    let n = name.to_ascii_lowercase();
    DirectiveName::ALL
        .iter()
        .map(|d| (edit_distance(&n, d.as_str()), d.as_str()))
        .filter(|(dist, _)| *dist <= 2)
        .min()
        .map(|(_, s)| s)
}

const SANDBOX_FLAGS: [&str; 14] = [
    "allow-downloads",
    "allow-forms",
    "allow-modals",
    "allow-orientation-lock",
    "allow-pointer-lock",
    "allow-popups",
    "allow-popups-to-escape-sandbox",
    "allow-presentation",
    "allow-same-origin",
    "allow-scripts",
    "allow-storage-access-by-user-activation",
    "allow-top-navigation",
    "allow-top-navigation-by-user-activation",
    "allow-top-navigation-to-custom-protocols",
];

const UNQUOTED: [&str; 9] = [
    "self",
    "none",
    "unsafe-inline",
    "unsafe-eval",
    "strict-dynamic",
    "unsafe-hashes",
    "wasm-unsafe-eval",
    "report-sample",
    "unsafe-allow-redirects",
];

/// Lint a set of policies (as one document would have them).
pub fn lint(policies: &[Policy]) -> Vec<Finding> {
    let mut findings = Vec::new();
    for (i, p) in policies.iter().enumerate() {
        let mut out = Out { findings: &mut findings, policy: i };
        lint_policy(p, &mut out);
    }
    let enforced = policies.iter().filter(|p| p.disposition == Disposition::Enforce).count();
    if enforced > 1 {
        findings.push(Finding {
            severity: Severity::Info,
            code: "several-policies",
            policy: 0,
            directive: None,
            message: alloc::format!(
                "{enforced} enforced policies: a load must pass every one of them, so a source added to one policy never relaxes another"
            ),
        });
    }
    findings
}

fn lint_policy(p: &Policy, out: &mut Out) {
    for d in &p.diagnostics {
        let dir = d.directive.as_deref().and_then(DirectiveName::parse);
        let (code, sev) = match d.kind {
            DiagnosticKind::InvalidDirectiveName => ("invalid-directive-name", Severity::Warning),
            DiagnosticKind::UnknownDirective => ("unknown-directive", Severity::Warning),
            DiagnosticKind::DuplicateDirective => ("duplicate-directive", Severity::Warning),
            DiagnosticKind::InvalidValueCharacters => ("invalid-value-characters", Severity::Warning),
            DiagnosticKind::NotInReportOnly => ("ignored-in-report-only", Severity::Warning),
            DiagnosticKind::NotInMeta => ("ignored-in-meta", Severity::Warning),
            DiagnosticKind::SourceLooksLikeDirective => ("missing-semicolon", Severity::Warning),
            DiagnosticKind::InvalidSource => ("invalid-source", Severity::Warning),
            DiagnosticKind::PathQueryOrFragment => ("path-query-ignored", Severity::Warning),
            DiagnosticKind::NoneWithOthers => ("none-with-others", Severity::Warning),
            DiagnosticKind::KeywordNotHere => ("keyword-not-here", Severity::Warning),
            DiagnosticKind::NotForFrameAncestors => ("frame-ancestors-keyword", Severity::Warning),
            DiagnosticKind::ValueIgnored => ("value-ignored", Severity::Warning),
        };
        let mut msg = d.to_string();
        if d.kind == DiagnosticKind::UnknownDirective && crate::directive::retired_name_note(&d.text).is_none() {
            if let Some(s) = closest_directive(&d.text) {
                msg.push_str(&alloc::format!("; did you mean '{s}'?"));
            }
        }
        out.push(sev, code, dir, msg);
    }

    let script_src = p.operative(DirectiveName::ScriptSrcElem);
    for dir in &p.directives {
        match &dir.value {
            Value::Sources(list) => lint_list(p, dir.name, &dir.raw_value, list, out),
            Value::Tokens(tokens) => lint_tokens(dir.name, tokens, out),
        }
    }

    // 'strict-dynamic' in default-src also kills 'unsafe-inline' for styles.
    if let Some(def) = p.sources(DirectiveName::DefaultSrc) {
        let styles_fall_back = p.get(DirectiveName::StyleSrc).is_none()
            && (p.get(DirectiveName::StyleSrcElem).is_none() || p.get(DirectiveName::StyleSrcAttr).is_none());
        if def.allow_dynamic && def.allow_inline && !def.has_nonce_or_hash() && styles_fall_back {
            out.warn(
                "strict-dynamic-blocks-inline-styles",
                DirectiveName::DefaultSrc,
                "default-src has 'strict-dynamic', so Chromium ignores its 'unsafe-inline' for inline styles too (styles fall back to default-src); add a style-src with 'unsafe-inline'".into(),
            );
        }
    }

    if let Some((d, list)) = script_src {
        if list.allow_dynamic && !list.has_nonce_or_hash() {
            out.warn(
                "strict-dynamic-without-nonce",
                d,
                alloc::format!(
                    "{} has 'strict-dynamic' but no nonce or hash: no script in the page markup can run, so no script can load others either",
                    d.as_str()
                ),
            );
        }
    }

    if p.disposition == Disposition::Report
        && p.get(DirectiveName::ReportUri).is_none()
        && p.get(DirectiveName::ReportTo).is_none()
    {
        out.info(
            "report-only-without-endpoint",
            None,
            "report-only policy without report-uri or report-to: violations only reach the console and securitypolicyviolation events".into(),
        );
    }

    if p.get(DirectiveName::DefaultSrc).is_some() {
        let missing: Vec<&str> = [DirectiveName::BaseUri, DirectiveName::FormAction, DirectiveName::FrameAncestors]
            .iter()
            .filter(|d| p.get(**d).is_none() && (p.delivery == crate::policy::Delivery::Header || **d != DirectiveName::FrameAncestors))
            .map(|d| d.as_str())
            .collect();
        if !missing.is_empty() {
            out.info(
                "default-src-does-not-cover",
                Some(DirectiveName::DefaultSrc),
                alloc::format!("default-src does not apply to {}; they allow everything unless set", missing.join(", ")),
            );
        }
    }
}

fn is_inline_directive(d: DirectiveName) -> bool {
    d.is_script_directive() || d.is_style_directive()
}

fn lint_list(p: &Policy, d: DirectiveName, raw: &str, list: &SourceList, out: &mut Out) {
    let name = d.as_str();
    if raw.is_empty() {
        out.warn(
            "empty-source-list",
            d,
            alloc::format!("{name} has no value, which is the same as 'none': it blocks everything it governs"),
        );
    } else if list.is_none() && list.tokens.iter().all(|t| matches!(t.kind, TokenKind::Invalid | TokenKind::NotHere | TokenKind::ExperimentalHash)) {
        out.warn(
            "all-sources-invalid",
            d,
            alloc::format!("every expression in {name} was dropped, so it acts as 'none'"),
        );
    }

    for t in &list.tokens {
        if t.kind != TokenKind::Source {
            continue;
        }
        let bare = t.text.to_ascii_lowercase();
        if UNQUOTED.contains(&bare.as_str()) || bare.starts_with("nonce-") || bare.starts_with("sha256-") || bare.starts_with("sha384-") || bare.starts_with("sha512-") {
            out.warn(
                "unquoted-keyword",
                d,
                alloc::format!("'{}' in {name} is read as a host name; keywords, nonces and hashes need single quotes: '{}'", t.text, t.text),
            );
        }
    }
    for s in &list.sources {
        if let Some(h) = &s.host {
            if h.name.ends_with('.') {
                out.warn(
                    "host-trailing-dot",
                    d,
                    alloc::format!("'{}' ends with a dot, so it never equals a URL host written without one", s.text),
                );
            }
        }
        if let crate::source::PortPattern::Number(n) = s.port {
            if n > 65535 {
                out.warn("port-out-of-range", d, alloc::format!("'{}' has port {n}, which no URL can have", s.text));
            }
        }
    }

    let script = d.is_script_directive() && d != DirectiveName::DefaultSrc || d == DirectiveName::DefaultSrc;
    let has_hosts = !list.sources.is_empty() || list.allow_self || list.allow_star;

    if list.allow_inline && is_inline_directive(d) {
        if list.has_nonce_or_hash() {
            out.warn(
                "unsafe-inline-ignored",
                d,
                alloc::format!("{name}: 'unsafe-inline' is ignored because a nonce or hash is present (keep it only as a fallback for CSP1 browsers)"),
            );
        } else if list.allow_dynamic && d.is_script_directive() {
            out.warn(
                "unsafe-inline-ignored",
                d,
                alloc::format!("{name}: 'unsafe-inline' is ignored for scripts because 'strict-dynamic' is present"),
            );
        }
    }
    if list.allow_dynamic {
        if script && d.is_script_directive() {
            if has_hosts {
                out.warn(
                    "strict-dynamic-ignores-hosts",
                    d,
                    alloc::format!("{name}: 'strict-dynamic' turns off host-sources, 'self' and '*' for scripts (they only serve browsers without CSP3)"),
                );
            }
        } else if matches!(d, DirectiveName::WorkerSrc | DirectiveName::ChildSrc) {
            out.warn(
                "strict-dynamic-allows-all-workers",
                d,
                alloc::format!("{name}: with 'strict-dynamic' Chromium lets every worker load, whatever its URL"),
            );
        } else {
            out.warn(
                "keyword-no-effect",
                d,
                alloc::format!("{name}: 'strict-dynamic' only affects scripts (and workers in Chromium); it does nothing here"),
            );
        }
    }
    if !is_inline_directive(d) {
        if list.allow_inline {
            out.warn("keyword-no-effect", d, alloc::format!("{name}: 'unsafe-inline' only affects scripts and styles; it does nothing here"));
        }
        if list.has_nonce_or_hash() {
            out.warn(
                "nonce-hash-no-effect",
                d,
                alloc::format!("{name}: nonces and hashes only apply to scripts and styles; they do nothing here"),
            );
        }
        if list.allow_unsafe_hashes {
            out.warn("keyword-no-effect", d, alloc::format!("{name}: 'unsafe-hashes' only affects scripts and styles"));
        }
    }
    if (list.allow_eval || list.allow_wasm_unsafe_eval || list.allow_trusted_types_eval || list.allow_wasm_eval)
        && !matches!(d, DirectiveName::ScriptSrc | DirectiveName::DefaultSrc)
    {
        out.warn(
            "eval-keyword-no-effect",
            d,
            alloc::format!("{name}: eval and WebAssembly are checked against script-src (then default-src) only; the eval keywords do nothing here"),
        );
    } else if list.allow_eval && matches!(d, DirectiveName::DefaultSrc) && p.get(DirectiveName::ScriptSrc).is_some() {
        out.warn(
            "eval-keyword-no-effect",
            d,
            "default-src: 'unsafe-eval' does nothing because script-src is set (eval checks script-src first)".into(),
        );
    }
    if list.allow_wasm_eval {
        out.warn(
            "wasm-eval",
            d,
            alloc::format!("{name}: 'wasm-eval' only works for browser extensions; web pages need 'wasm-unsafe-eval'"),
        );
    }
    if matches!(d, DirectiveName::ScriptSrcAttr | DirectiveName::StyleSrcAttr) && !list.hashes.is_empty() && !list.allow_unsafe_hashes {
        out.warn(
            "hash-needs-unsafe-hashes",
            d,
            alloc::format!("{name}: hashes only match attributes when 'unsafe-hashes' is also present"),
        );
    }
    if matches!(d, DirectiveName::ScriptSrcAttr | DirectiveName::StyleSrcAttr) && !list.nonces.is_empty() {
        out.warn("nonce-hash-no-effect", d, alloc::format!("{name}: nonces never apply to attributes"));
    }
    for h in &list.hashes {
        if h.algorithm != Algorithm::Ed25519 && h.digest.len() != h.algorithm.len() {
            out.warn(
                "hash-length",
                d,
                alloc::format!(
                    "{}: decodes to {} bytes, but {} digests are {} bytes; it can never match",
                    h.text,
                    h.digest.len(),
                    h.algorithm.name(),
                    h.algorithm.len()
                ),
            );
        }
        if h.text.to_ascii_lowercase().starts_with("'sha-") {
            out.info(
                "hash-prefix-portability",
                Some(d),
                alloc::format!("{}: Chromium accepts 'sha-256-' style prefixes, the specification and other browsers want 'sha256-'", h.text),
            );
        }
    }
    for n in &list.nonces {
        if n.trim_end_matches('=').len() < 16 {
            out.info(
                "short-nonce",
                Some(d),
                alloc::format!("nonce '{n}' is short; CSP asks for at least 128 random bits (22 base64 characters), new for every response"),
            );
        }
    }
    for t in &list.tokens {
        match t.kind {
            TokenKind::ExperimentalHash => out.warn(
                "experimental-hash",
                d,
                alloc::format!("{}: URL and eval hashes are an experiment behind a Chromium flag; ignored", t.text),
            ),
            TokenKind::Keyword(Keyword::ReportSample) if !is_inline_directive(d) => {
                out.info("keyword-no-effect", Some(d), alloc::format!("{name}: 'report-sample' only adds samples for scripts and styles"))
            }
            _ => {}
        }
    }
}

fn lint_tokens(d: DirectiveName, tokens: &[String], out: &mut Out) {
    match d {
        DirectiveName::Sandbox => {
            for t in tokens {
                if !SANDBOX_FLAGS.iter().any(|f| f.eq_ignore_ascii_case(t)) {
                    out.warn("sandbox-flag", d, alloc::format!("sandbox: '{t}' is not a sandbox flag; ignored"));
                }
            }
        }
        DirectiveName::RequireTrustedTypesFor => {
            if !tokens.iter().any(|t| t == "'script'") {
                out.warn(
                    "trusted-types-value",
                    d,
                    "require-trusted-types-for needs the value 'script' (with quotes); without it nothing is required".into(),
                );
            }
        }
        DirectiveName::ReportUri if tokens.is_empty() => {
            out.warn("report-uri-empty", d, "report-uri has no URL; nothing is reported".into());
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::policy::{Delivery, Policy};

    fn codes(csp: &str) -> Vec<&'static str> {
        let p = Policy::parse(csp, Disposition::Enforce, Delivery::Header);
        lint(&[p]).into_iter().filter(|f| f.severity == Severity::Warning).map(|f| f.code).collect()
    }

    #[test]
    fn findings() {
        assert_eq!(codes("script-src 'nonce-abcdefghijklmnopqrstuv' 'unsafe-inline'"), ["unsafe-inline-ignored"]);
        assert_eq!(codes("script-src self"), ["unquoted-keyword"]);
        assert_eq!(codes("scirpt-src 'self'"), ["unknown-directive"]);
        assert!(codes("default-src 'strict-dynamic' 'unsafe-inline' 'self'").contains(&"strict-dynamic-blocks-inline-styles"));
        assert!(codes("script-src 'strict-dynamic'").contains(&"strict-dynamic-without-nonce"));
        assert_eq!(codes("img-src 'unsafe-eval'"), ["eval-keyword-no-effect"]);
        assert_eq!(codes("script-src 'sha256-abc'"), ["hash-length"]);
        assert_eq!(codes("img-src 'none' https:"), ["none-with-others"]);
        assert_eq!(codes("img-src"), ["empty-source-list"]);
        assert_eq!(codes("script-src 'self' img-src *"), ["missing-semicolon"]);
        assert!(codes("script-src 'self'; img-src 'self'").is_empty());
    }
}
