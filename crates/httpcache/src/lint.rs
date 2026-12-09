//! Header advice: the mistakes people (and code assistants) make with
//! `Cache-Control`, `Expires`, `Pragma`, `Vary` and validators, each tied to
//! the RFC clause that makes it a mistake.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use crate::{CacheKind, Directives, Profile, Scenario, Verdict, cc, date, evaluate_core};

/// How much a finding matters (CLI.md severities).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Severity {
    Low,
    Medium,
    High,
}

impl Severity {
    pub fn name(self) -> &'static str {
        match self {
            Severity::Low => "low",
            Severity::Medium => "medium",
            Severity::High => "high",
        }
    }
    pub fn parse(s: &str) -> Option<Severity> {
        match s {
            "low" => Some(Severity::Low),
            "medium" => Some(Severity::Medium),
            "high" => Some(Severity::High),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Finding {
    /// `httpcache/<kebab-name>`.
    pub rule: &'static str,
    pub severity: Severity,
    pub message: String,
}

/// Directive names people mistype; caches ignore them silently.
const TYPOS: [(&str, &str); 12] = [
    ("max_age", "max-age"),
    ("maxage", "max-age"),
    ("max-age:", "max-age"),
    ("smaxage", "s-maxage"),
    ("s-max-age", "s-maxage"),
    ("s_maxage", "s-maxage"),
    ("no_cache", "no-cache"),
    ("nocache", "no-cache"),
    ("no_store", "no-store"),
    ("nostore", "no-store"),
    ("must_revalidate", "must-revalidate"),
    ("mustrevalidate", "must-revalidate"),
];

const KNOWN: [&str; 17] = [
    "max-age",
    "s-maxage",
    "no-cache",
    "no-store",
    "no-transform",
    "must-revalidate",
    "proxy-revalidate",
    "must-understand",
    "private",
    "public",
    "immutable",
    "stale-while-revalidate",
    "stale-if-error",
    "only-if-cached",
    "max-stale",
    "min-fresh",
    "pre-check",
];

/// Edit distance counting an adjacent swap as one edit (optimal string
/// alignment), or `max + 1` when the lengths alone rule it out.
fn distance(a: &str, b: &str, max: usize) -> usize {
    let (a, b) = (a.as_bytes(), b.as_bytes());
    if a.len().abs_diff(b.len()) > max {
        return max + 1;
    }
    let w = b.len() + 1;
    let mut d = alloc::vec![0usize; (a.len() + 1) * w];
    for i in 0..=a.len() {
        for j in 0..=b.len() {
            d[i * w + j] = if i == 0 {
                j
            } else if j == 0 {
                i
            } else {
                let mut v = (d[(i - 1) * w + j - 1] + usize::from(a[i - 1] != b[j - 1])).min(d[(i - 1) * w + j] + 1).min(d[i * w + j - 1] + 1);
                if i > 1 && j > 1 && a[i - 1] == b[j - 2] && a[i - 2] == b[j - 1] {
                    v = v.min(d[(i - 2) * w + j - 2] + 1);
                }
                v
            };
        }
    }
    d[a.len() * w + b.len()]
}

/// The standard directive an unknown name is most likely a misspelling of.
fn misspelling_of(lower: &str) -> Option<&'static str> {
    if let Some((_, right)) = TYPOS.iter().find(|(t, _)| *t == lower) {
        return Some(right);
    }
    let squashed: String = lower.chars().filter(|c| *c != '-' && *c != '_').collect();
    KNOWN.iter().copied().filter(|k| *k != "pre-check").find(|k| {
        let ks: String = k.chars().filter(|c| *c != '-').collect();
        squashed == ks || (k.len() >= 6 && distance(lower, k, 2) <= if k.len() >= 10 { 2 } else { 1 })
    })
}

fn header(h: &[(String, String)], name: &str) -> Option<String> {
    let mut out: Option<String> = None;
    for (k, v) in h {
        if k.eq_ignore_ascii_case(name) {
            match &mut out {
                None => out = Some(String::from(v.trim_matches([' ', '\t']))),
                Some(o) => {
                    o.push_str(", ");
                    o.push_str(v.trim_matches([' ', '\t']));
                }
            }
        }
    }
    out
}

/// Advice for the response in `s` (independent of the cache kind: rules
/// that only bite in shared caches evaluate a shared cache themselves).
pub fn lint(s: &Scenario, v: &Verdict) -> Vec<Finding> {
    let mut f = Vec::new();
    let mut add = |rule: &'static str, severity: Severity, message: String| f.push(Finding { rule, severity, message });
    let h = &s.response.headers;
    let ccv = header(h, "cache-control");
    let d = Directives::parse(ccv.as_deref().unwrap_or(""));
    for p in &d.problems {
        add("httpcache/invalid-cache-control", Severity::Medium, format!("Cache-Control: {p} (RFC 9111 §5.2 grammar: token[=token/quoted-string], comma-separated)"));
    }
    let mut seen: Vec<String> = Vec::new();
    for dir in &d.list {
        let lower = dir.name.to_ascii_lowercase();
        if let Some(right) = misspelling_of(&lower).filter(|_| !KNOWN.contains(&lower.as_str())) {
            add("httpcache/unknown-directive", Severity::High, format!("'{}' is not a directive; caches ignore it. Did you mean '{right}'?", dir.name));
        } else if !KNOWN.contains(&lower.as_str()) && lower != "post-check" {
            add("httpcache/unknown-directive", Severity::Low, format!("'{}' is not a standard Cache-Control directive; caches that do not know it ignore it (RFC 9111 §5.2.3)", dir.name));
        }
        if dir.name != lower {
            add(
                "httpcache/directive-case",
                Severity::Medium,
                format!("'{}': directive names are case-insensitive (RFC 9111 §5.2), but not every cache compares them that way; write '{lower}'", dir.name),
            );
        }
        if seen.contains(&lower) && matches!(lower.as_str(), "max-age" | "s-maxage" | "stale-while-revalidate" | "stale-if-error") {
            add(
                "httpcache/duplicate-directive",
                Severity::Medium,
                format!("{lower} appears more than once: RFC 9111 §4.2.1 says use the first or treat the response as stale; http-cache-semantics uses the last"),
            );
        }
        seen.push(lower.clone());
        if matches!(lower.as_str(), "max-age" | "s-maxage" | "stale-while-revalidate" | "stale-if-error") {
            match dir.value.as_deref() {
                Some(a) if cc::delta_seconds(Some(a)).is_some() => {
                    // A quoted argument is accepted (RFC 9111 §5.2) but must not be generated.
                    if ccv.as_deref().is_some_and(|c| c.contains(&format!("{}=\"", dir.name))) {
                        add("httpcache/quoted-argument", Severity::Low, format!("{lower}=\"{a}\": senders MUST use the token form {lower}={a} (RFC 9111 §5.2.2.1)"));
                    }
                }
                a => add(
                    "httpcache/invalid-argument",
                    Severity::High,
                    format!(
                        "{lower}{} is not delta-seconds (digits only): RFC 9111 §4.2.1 treats the response as stale; http-cache-semantics reads it with parseInt",
                        a.map(|a| format!("={a}")).unwrap_or_default()
                    ),
                ),
            }
        }
    }
    let has = |n: &str| d.has(n);
    if has("no-store") && (has("max-age") || has("s-maxage") || has("public") || header(h, "expires").is_some()) && !has("must-understand") {
        add("httpcache/no-store-wins", Severity::Medium, String::from("no-store together with max-age/s-maxage/public/Expires: no-store wins and nothing is stored (RFC 9111 §5.2.2.5)"));
    }
    if has("no-cache") && !has("no-store") {
        add(
            "httpcache/no-cache-stores",
            Severity::Low,
            String::from("no-cache does not keep the response out of caches: they store it and revalidate on every use (RFC 9111 §5.2.2.4). Use no-store to prevent storing"),
        );
    }
    if has("private") && has("public") {
        add("httpcache/private-and-public", Severity::Medium, String::from("both private and public: shared caches obey private (the most restrictive, RFC 9111 §4.2.1)"));
    }
    if has("private") && has("s-maxage") {
        add("httpcache/s-maxage-unused", Severity::Low, String::from("s-maxage has no effect: private keeps the response out of the shared caches s-maxage is for"));
    }
    if let Some(e) = header(h, "expires") {
        if has("max-age") || has("s-maxage") {
            add("httpcache/expires-ignored", Severity::Low, String::from("Expires is ignored when max-age (or, in shared caches, s-maxage) is present (RFC 9111 §5.3)"));
        } else if date::parse(&e, s.response_time).is_none() {
            add(
                "httpcache/expires-invalid",
                Severity::Medium,
                format!("Expires: {e} is not an HTTP-date, so caches treat the response as already expired (RFC 9111 §5.3); say max-age=0 or no-cache if that is the intent"),
            );
        }
    }
    for name in ["date", "last-modified"] {
        if let Some(x) = header(h, name) {
            if date::parse(&x, s.response_time).is_none() {
                add("httpcache/invalid-date", Severity::Medium, format!("{name}: {x} is not an HTTP-date (IMF-fixdate: Sun, 06 Nov 1994 08:49:37 GMT); caches ignore it (RFC 9110 §5.6.7)"));
            }
        }
    }
    if let Some(a) = header(h, "age") {
        if cc::delta_seconds(Some(a.split(',').next().unwrap_or("").trim())).is_none() {
            add("httpcache/invalid-age", Severity::Low, format!("Age: {a} is not a non-negative integer; caches ignore it (RFC 9111 §5.1)"));
        }
    }
    if header(h, "pragma").is_some_and(|p| p.to_ascii_lowercase().contains("no-cache")) {
        if ccv.is_none() {
            add(
                "httpcache/pragma-response",
                Severity::Medium,
                String::from(
                    "Pragma: no-cache has no defined meaning in a response (RFC 9111 §5.4); Chromium and http-cache-semantics honor it, RFC caches need Cache-Control: no-cache",
                ),
            );
        } else if !has("no-cache") && !has("no-store") {
            add(
                "httpcache/pragma-response",
                Severity::Medium,
                String::from(
                    "Pragma: no-cache next to Cache-Control: RFC 9111 caches and http-cache-semantics ignore it (§5.4), but Chromium treats it as no-cache and revalidates on every use",
                ),
            );
        }
    }
    for (name, rule) in [("no-cache", "§5.2.2.4"), ("private", "§5.2.2.7")] {
        if let Some(Some(a)) = d.arg(name).filter(|a| a.is_some_and(|a| !a.trim().is_empty())) {
            let what = if name == "no-cache" {
                "caches may reuse the response but must not send those fields without revalidation (Chromium does exactly that)"
            } else {
                "shared caches may store the response without those fields"
            };
            add(
                "httpcache/qualified-directive",
                Severity::Low,
                format!("{name}=\"{a}\": {what} (RFC 9111 {rule}); http-cache-semantics, and many caches (RFC 9111 notes it), treat it as plain {name}"),
            );
        }
    }
    let explicit = has("max-age") || has("s-maxage") || header(h, "expires").is_some();
    if !explicit && !has("no-cache") && !has("no-store") && header(h, "last-modified").is_some() && v.storable && v.source == crate::Source::Heuristic {
        add(
            "httpcache/heuristic-freshness",
            Severity::Medium,
            format!(
                "no max-age or Expires: caches may reuse this for {} s without asking (10% of the time since Last-Modified, RFC 9111 §4.2.2). Set max-age or no-cache explicitly",
                v.lifetime
            ),
        );
    }
    let needs_validation = has("no-cache") || (v.storable && v.lifetime == 0.0);
    if needs_validation && header(h, "etag").is_none() && header(h, "last-modified").is_none() && !has("no-store") && v.storable {
        add(
            "httpcache/no-validator",
            Severity::Low,
            String::from("revalidation needs ETag or Last-Modified; without them every reuse downloads the full response again (RFC 9111 §4.3.1)"),
        );
    }
    if has("immutable") && !has("max-age") && !has("s-maxage") {
        add(
            "httpcache/immutable-without-max-age",
            Severity::Medium,
            String::from(
                "immutable does not set a lifetime (RFC 8246 §2): add max-age (e.g. max-age=31536000). http-cache-semantics 4.3.0 instead keeps it fresh for 86,400,000 s (1000 days)",
            ),
        );
    }
    if (has("stale-while-revalidate") || has("stale-if-error")) && (has("no-cache") || has("must-revalidate")) {
        add(
            "httpcache/stale-forbidden",
            Severity::Low,
            String::from("stale-while-revalidate / stale-if-error have no effect with no-cache or must-revalidate, which forbid serving stale (RFC 9111 §4.2.4)"),
        );
    }
    if has("max-age") && d.arg("max-age") == Some(Some("0")) && !has("must-revalidate") && !has("no-cache") {
        add(
            "httpcache/max-age-zero",
            Severity::Low,
            String::from("max-age=0 alone still lets a disconnected cache serve the response stale (RFC 9111 §4.2.4); use no-cache (or add must-revalidate) to always revalidate"),
        );
    }
    if let Some(vary) = header(h, "vary") {
        if vary.split(',').any(|x| x.trim() == "*") {
            add("httpcache/vary-star", Severity::Low, String::from("Vary: * makes every stored copy unusable without revalidation (RFC 9111 §4.1)"));
        }
    }
    // Rules about shared caches look at a shared cache whatever was asked.
    let mut shared = s.clone();
    shared.cache = CacheKind::Shared;
    shared.next = None;
    let sv = evaluate_core(&shared, Profile::RFC9111);
    if sv.storable && header(h, "set-cookie").is_some() {
        add(
            "httpcache/set-cookie-shared",
            Severity::High,
            String::from(
                "a shared cache may store this response with its Set-Cookie and hand that cookie to other users (RFC 9111 §7.3); add private or no-store, or drop Set-Cookie",
            ),
        );
    }
    if sv.storable && header(&s.request.headers, "authorization").is_some() {
        add(
            "httpcache/authorized-shared",
            Severity::Medium,
            String::from("the request carries Authorization, and must-revalidate/public/s-maxage lets shared caches store the response for other users (RFC 9111 §3.5)"),
        );
    }
    f
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn misspellings() {
        for (typo, right) in [
            ("must-revalidte", "must-revalidate"),
            ("max_age", "max-age"),
            ("maxage", "max-age"),
            ("s-max-age", "s-maxage"),
            ("no-cahce", "no-cache"),
            ("stale-while-revalidat", "stale-while-revalidate"),
            ("privat", "private"),
            ("imutable", "immutable"),
            ("nostore", "no-store"),
        ] {
            assert_eq!(misspelling_of(typo), Some(right), "{typo}");
        }
        for fine in ["x-note", "community", "pre-check", "post-check", "no-transform", "max-stale", "min-fresh"] {
            assert!(misspelling_of(fine).is_none() || KNOWN.contains(&fine), "{fine}");
        }
        assert_eq!(distance("kitten", "sitting", 5), 3);
        assert!(distance("a", "abcdef", 2) > 2);
    }
}
