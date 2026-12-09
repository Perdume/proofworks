//! `check`: does every program that reads this value read the same thing?
//!
//! Each kind is a thin adapter from one engine crate to the common
//! [`Report`]. The engines own the knowledge (and the oracle corpora that
//! back it); this module only decides how a result is worded.

use crate::report::{show_bytes, Finding, Reading, Report, Severity, Verdict};
use crate::rules;

/// One kind of value `check` understands.
pub struct Kind {
    /// Name on the command line.
    pub name: &'static str,
    /// What is compared, in one line.
    pub about: &'static str,
    /// The readers the engine models or was measured against.
    pub readers: &'static str,
    /// An input that shows a disagreement.
    pub example: &'static str,
    run: fn(&[u8]) -> Result<Report, String>,
}

/// Every kind, in the order `proofkit list` prints them.
pub const KINDS: &[Kind] = &[
    Kind {
        name: "url",
        about: "which host and port each URL parser extracts",
        readers: "WHATWG (browsers, fetch, Node), Go net/url, Python urllib.parse, urllib3, requests",
        example: "http://127.0.0.1:80\\@example.com/",
        run: url,
    },
    Kind {
        name: "ip",
        about: "which address a host string leads to",
        readers: "Python ipaddress and Go netip (strict); the WHATWG URL host parser; getaddrinfo of glibc 2.39 and musl 1.2 (64- and 32-bit)",
        example: "0177.0.0.1",
        run: crate::guards::ip,
    },
    Kind {
        name: "domain",
        about: "which ASCII domain each IDNA standard converts a name to",
        readers: "UTS #46 (browsers), IDNA2008 (libidn2, curl, Python idna), IDNA2003 (Python codec, Java)",
        example: "faß.de",
        run: crate::guards::domain,
    },
    Kind {
        name: "query",
        about: "which parameters each query-string parser sees",
        readers: "Go net/url, Python parse_qs, Node URLSearchParams",
        example: "a=1;b=2&c",
        run: query,
    },
    Kind {
        name: "cookie",
        about: "which cookies each server stack hands to the application",
        readers: "Go, Python, Django, Flask, Express (cookie 0.7 and 2), Rack, Tomcat, PHP, Rust cookie",
        example: "a=1; a=2",
        run: crate::guards::cookie,
    },
    Kind {
        name: "content-type",
        about: "which type and charset each parser reads from a Content-Type value",
        readers: "browsers (WHATWG MIME Sniffing), Go mime.ParseMediaType, Python email.message",
        example: "text/html;test;charset=gbk",
        run: crate::guards::content_type,
    },
    Kind {
        name: "data-url",
        about: "which type and body each client decodes from a data: URL",
        readers: "browsers (WHATWG Fetch), Python urllib, PHP, axios, node-fetch, Rust data-url",
        example: "data:text/html; BASE64,PGI+",
        run: crate::guards::data_url,
    },
    Kind {
        name: "base64",
        about: "which bytes each base64 decoder returns",
        readers: "25 decoder calls: Python, Go, Node, browsers, Java, Ruby, PHP, Perl",
        example: "aGk=aGk=",
        run: base64,
    },
    Kind {
        name: "hex",
        about: "which bytes each hex decoder returns",
        readers: "Go encoding/hex, Python bytes.fromhex, Node Buffer",
        example: "dead beef",
        run: hex,
    },
    Kind {
        name: "percent",
        about: "what each percent-decoder returns",
        readers: "Python unquote, JavaScript decodeURIComponent, Go QueryUnescape",
        example: "a+b%ff",
        run: percent,
    },
    Kind {
        name: "int",
        about: "which integer each parser reads",
        readers: "Go strconv, Python int(), JavaScript parseInt/Number, C strtol",
        example: "010",
        run: int,
    },
    Kind {
        name: "float",
        about: "which number each float parser reads",
        readers: "Go strconv.ParseFloat, Python float(), JavaScript Number/parseFloat, C strtod",
        example: "0x1p4",
        run: float,
    },
    Kind {
        name: "json",
        about: "whether JSON parsers agree on a document's value",
        readers: "Go encoding/json, Python json, JavaScript JSON.parse",
        example: "{\"id\": 9007199254740993}",
        run: json,
    },
    Kind {
        name: "image",
        about: "how container tools resolve an image reference",
        readers: "distribution, containerd, go-containerregistry",
        example: "MyRegistry/app:1.0",
        run: image,
    },
    Kind {
        name: "version",
        about: "whether package ecosystems agree on a version string",
        readers: "SemVer 2.0.0 (node-semver), PEP 440 (packaging), Go modules",
        example: "1.2.3-1",
        run: version,
    },
];

/// The kind with this name.
pub fn find(name: &str) -> Option<&'static Kind> {
    KINDS.iter().find(|k| k.name == name)
}

/// Run one check. The error is a usage message (unknown kind, or input a
/// text-only kind cannot take).
pub fn check(kind: &str, input: &[u8]) -> Result<Report, String> {
    match find(kind) {
        Some(k) => (k.run)(input),
        None => {
            let names: Vec<&str> = KINDS.iter().map(|k| k.name).collect();
            Err(format!("unknown kind '{kind}' (kinds: {})", names.join(", ")))
        }
    }
}

// ---- helpers -----------------------------------------------------------------

pub(crate) fn text<'a>(kind: &str, input: &'a [u8]) -> Result<&'a str, String> {
    core::str::from_utf8(input).map_err(|_| format!("{kind}: the input is not valid UTF-8 text"))
}

pub(crate) fn lossy(input: &[u8]) -> String {
    String::from_utf8_lossy(input).into_owned()
}

/// A finding whose rule is named after the engine's own name for the hazard.
pub(crate) fn finding(kind: &str, debug: &str, message: Option<String>) -> Finding {
    let rule = format!("{kind}/{}", rules::name_of(debug));
    let (severity, title) = rules::describe(&rule);
    Finding { rule, severity, message: message.unwrap_or(title), line: None }
}

/// Low findings are notes; anything stronger is a disagreement.
pub(crate) fn disagrees(report: &Report) -> bool {
    report.findings.iter().any(|f| f.severity > Severity::Low)
}

/// The common shape of the hazard engines: a strict parser plus a list of
/// reasons readers would disagree.
fn from_hazards(kind: &str, input: &[u8], hazards: Vec<String>, strict: Result<String, String>, readers: &str) -> Report {
    let mut report = Report::new(kind, &lossy(input), Verdict::Consistent, "");
    for debug in &hazards {
        report.push(finding(kind, debug, None));
    }
    if disagrees(&report) {
        report.verdict = Verdict::Divergent;
        report.summary = format!("{readers} do not read this the same way.");
    } else {
        match strict {
            Ok(value) => {
                report.verdict = Verdict::Consistent;
                report.summary = format!("{readers} all read {value}.");
            }
            Err(why) => {
                report.verdict = Verdict::Rejected;
                report.summary = format!("Not accepted by the strict parser ({why}); no disagreement between readers is known.");
            }
        }
    }
    report
}

// ---- url ---------------------------------------------------------------------

fn url(input: &[u8]) -> Result<Report, String> {
    use urlguard::{Backend, Verdict as V};
    let text = text("url", input)?;
    let a = urlguard::analyze(text);
    let (verdict, summary) = match a.verdict() {
        V::Consistent => (Verdict::Consistent, "Browsers and the server-side parsers extract the same host and port."),
        V::Divergent => (Verdict::Divergent, "Parsers do not agree on where this URL points."),
        V::PartiallyRejected => (Verdict::Divergent, "Some parsers accept this URL and others reject it."),
        V::Rejected => (Verdict::Rejected, "No parser accepts this as an absolute URL."),
    };
    let mut report = Report::new("url", text, verdict, summary);

    let whatwg = match (a.whatwg_reading(), &a.whatwg) {
        (Some(r), _) => r.to_string(),
        (None, Err(e)) => format!("rejects ({e})"),
        (None, Ok(_)) => "(no host)".to_string(),
    };
    report.readings.push(Reading { reader: "WHATWG (browsers, fetch, Node)".into(), result: whatwg });
    let scheme = a.whatwg.as_ref().ok().map(|u| u.scheme().to_string());
    for b in Backend::ALL {
        let error = match b {
            Backend::Go => a.go.as_ref().err().map(|e| e.to_string()),
            Backend::Python => a.python.as_ref().err().map(|e| e.to_string()),
            Backend::Urllib3 => a.urllib3.as_ref().err().map(|e| e.to_string()),
            Backend::Requests => a.requests.as_ref().err().map(|e| e.to_string()),
        };
        let result = match (&scheme, a.reading(b), error) {
            (Some(s), _, _) if !b.handles(s) => "does not fetch this scheme".to_string(),
            (_, Some(r), _) => r.to_string(),
            (_, None, Some(e)) => format!("rejects ({e})"),
            (_, None, None) => "rejects".to_string(),
        };
        let reader = match b {
            Backend::Go => "Go net/url",
            Backend::Python => "Python urllib.parse",
            Backend::Urllib3 => "Python urllib3",
            Backend::Requests => "Python requests connects to",
        };
        report.readings.push(Reading { reader: reader.into(), result });
    }

    for f in a.findings() {
        let message = f.to_string();
        let message = message.strip_prefix("HOST MISMATCH: ").or(message.strip_prefix("PORT MISMATCH: ")).unwrap_or(&message).to_string();
        report.push(finding("url", &format!("{f:?}"), Some(message)));
    }

    if verdict == Verdict::Consistent {
        match urlguard::check(text, &["http", "https", "ws", "wss", "ftp"]) {
            Ok(checked) => report.canonical = Some(checked.url.href()),
            Err(rule) => report.push(Finding {
                rule: "url/outside-proven-subset".into(),
                severity: Severity::Low,
                message: format!("{rule} ({})", rule.code()),
                line: None,
            }),
        }
    }
    Ok(report)
}

// ---- base64 ------------------------------------------------------------------

fn base64(input: &[u8]) -> Result<Report, String> {
    let lint = b64strict::lint::lint(input);
    let groups = lint.groups();
    let accepted: Vec<&(Option<Vec<u8>>, Vec<b64strict::model::Model>)> = groups.iter().filter(|(bytes, _)| bytes.is_some()).collect();
    let mut report = Report::new("base64", &lossy(input), Verdict::Consistent, "");

    for reading in &lint.readings {
        let result = match &reading.bytes {
            Some(bytes) => show_bytes(bytes),
            None => "rejects".to_string(),
        };
        report.readings.push(Reading { reader: reading.model.name().into(), result });
    }
    for issue in &lint.issues {
        let rule = format!("base64/{}", issue.code());
        let (severity, _) = rules::describe(&rule);
        report.push(Finding { rule, severity: severity.min(Severity::Low), message: issue.to_string(), line: None });
    }

    if lint.canonical() {
        // The one spelling of these bytes in its dialect. Decoders built for
        // the other alphabet may still read it; that is their caller's bug,
        // not an ambiguity of the text, so it is a note.
        let names: Vec<&str> = lint.strict.iter().filter(|(_, r)| r.is_ok()).map(|(codec, _)| codec.name()).collect();
        report.verdict = Verdict::Consistent;
        report.canonical = Some(lossy(input));
        if accepted.len() >= 2 {
            let strict = lint.strict.iter().find_map(|(_, r)| r.as_ref().ok()).cloned().unwrap_or_default();
            let others: usize = accepted.iter().filter(|(bytes, _)| bytes.as_deref() != Some(strict.as_slice())).map(|(_, models)| models.len()).sum();
            report.summary = format!("Canonical base64 ({}). Decoders for the other alphabet read it differently.", names.join(", "));
            report.push(Finding {
                rule: "base64/other-alphabet".into(),
                severity: Severity::Low,
                message: format!("{others} of {} decoders, lenient ones built for the other alphabet, return different bytes than {}", lint.readings.len(), show_bytes(&strict)),
                line: None,
            });
        } else {
            report.summary = format!("Canonical base64 ({}): every decoder that accepts it returns the same bytes.", names.join(", "));
        }
    } else if accepted.len() >= 2 {
        report.verdict = Verdict::Divergent;
        report.summary = format!("Decoders accept this string and return {} different byte strings.", accepted.len());
        let parts: Vec<String> = accepted
            .iter()
            .map(|(bytes, models)| format!("{} of {} decoders read {}", models.len(), lint.readings.len(), show_bytes(bytes.as_deref().unwrap_or_default())))
            .collect();
        report.push(Finding { rule: "base64/differential".into(), severity: Severity::High, message: parts.join("; "), line: None });
    } else if let Some((Some(bytes), models)) = accepted.first() {
        report.verdict = Verdict::Divergent;
        report.summary = "Lenient decoders accept this spelling; strict decoders reject it.".to_string();
        report.push(Finding {
            rule: "base64/non-canonical".into(),
            severity: Severity::Medium,
            message: format!("{} of {} decoders accept it as {}; the canonical spelling of those bytes is different", models.len(), lint.readings.len(), show_bytes(bytes)),
            line: None,
        });
        let url_safe = input.iter().any(|b| matches!(b, b'-' | b'_'));
        report.canonical = Some(if url_safe { b64strict::URL_SAFE_NO_PAD.encode(bytes) } else { b64strict::STANDARD.encode(bytes) });
    } else {
        report.verdict = Verdict::Rejected;
        report.summary = "No decoder accepts this as base64.".to_string();
    }
    Ok(report)
}

// ---- hex, int, float, percent ------------------------------------------------

fn hex(input: &[u8]) -> Result<Report, String> {
    let hazards = hexguard::hazards(input).iter().map(|h| format!("{h:?}")).collect();
    let strict = hexguard::decode_strict(input);
    let value = strict.as_ref().map(|bytes| format!("the same {} byte(s)", bytes.len())).map_err(|e| crate::words(&e));
    let mut report = from_hazards("hex", input, hazards, value, "Go, Python and Node");
    if report.verdict == Verdict::Consistent {
        if let Ok(bytes) = strict {
            report.canonical = Some(crate::codec::hex_lower(&bytes));
        }
    }
    Ok(report)
}

fn int(input: &[u8]) -> Result<Report, String> {
    let hazards = numguard::hazards(input).iter().map(|h| format!("{h:?}")).collect();
    let strict = numguard::parse_strict(input);
    let value = strict.map(|v| v.to_string()).map_err(|e| crate::words(&e));
    let mut report = from_hazards("int", input, hazards, value, "Go, Python, JavaScript and C");
    if report.verdict == Verdict::Consistent {
        if let Ok(v) = strict {
            report.canonical = Some(v.to_string());
        }
    }
    Ok(report)
}

fn float(input: &[u8]) -> Result<Report, String> {
    let hazards = floatparse::hazards(input).iter().map(|h| format!("{h:?}")).collect();
    let strict = floatparse::parse_strict(input);
    let value = strict.map(|v| format!("{v:?}")).map_err(|e| crate::words(&e));
    Ok(from_hazards("float", input, hazards, value, "Go, Python, JavaScript and C"))
}

fn percent(input: &[u8]) -> Result<Report, String> {
    let hazards = pctguard::hazards(input).iter().map(|h| format!("{h:?}")).collect();
    let strict = pctguard::decode_strict(input);
    let value = strict.map(|bytes| show_bytes(&bytes)).map_err(|e| crate::words(&e));
    Ok(from_hazards("percent", input, hazards, value, "Python, JavaScript and Go"))
}

// ---- json --------------------------------------------------------------------

fn json(input: &[u8]) -> Result<Report, String> {
    use crate::scan::{json_reading, JsonReading, JSON_TOO_DEEP};
    // Text that is not UTF-8 is read as the readers that decode it anyway
    // read it, with U+FFFD where a byte is wrong.
    let text = String::from_utf8_lossy(input);
    let utf8 = matches!(text, std::borrow::Cow::Borrowed(_));
    let mut report = Report::new("json", &text, Verdict::Consistent, "");
    // The engine reads neither of these, and the parsers it models may: the
    // answer is that nothing was compared, never that the document is fine
    // or that it is refused.
    let not_checked = |report: &mut Report, why: &str, summary: &str| {
        report.push(Finding { rule: "json/not-checked".to_string(), severity: Severity::Medium, message: format!("not checked: {why}"), line: None });
        report.verdict = Verdict::NotChecked;
        report.summary = summary.to_string();
    };
    match json_reading(text.as_bytes()) {
        JsonReading::TooDeep(_) => not_checked(
            &mut report,
            JSON_TOO_DEEP,
            "Nested deeper than the 128 levels proofkit compares. Parsers read much further, so this may well be read; nothing in it was compared.",
        ),
        JsonReading::Invalid(_) => {
            report.verdict = Verdict::Rejected;
            report.summary = "Not valid JSON (RFC 8259).".to_string();
        }
        JsonReading::Strict | JsonReading::PythonOnly if !utf8 => not_checked(
            &mut report,
            "the value is not UTF-8 text",
            "The bytes are not UTF-8. Readers differ on that alone (Go puts U+FFFD where a byte in a string is wrong, Python's json module refuses the bytes); nothing else was compared.",
        ),
        JsonReading::Strict => {
            for hazard in jsonguard::hazards(input) {
                report.push(finding("json", &format!("{hazard:?}"), None));
            }
            if disagrees(&report) {
                report.verdict = Verdict::Divergent;
                report.summary = "Go, Python and JavaScript do not read the same value from this document.".to_string();
            } else {
                report.summary = "Valid JSON; Go, Python and JavaScript read the same value.".to_string();
                if report.findings.is_empty() {
                    report.canonical = jcs::canonicalize(&text).ok();
                }
            }
        }
        JsonReading::PythonOnly => {
            // Not JSON, but Python's json module reads NaN and Infinity by default.
            report.push(finding("json", "NanInfinityLiteral", None));
            report.verdict = Verdict::Divergent;
            report.summary = "Not valid JSON, but Python's json module accepts NaN and Infinity literals.".to_string();
        }
    }
    Ok(report)
}

// ---- query -------------------------------------------------------------------

fn query(input: &[u8]) -> Result<Report, String> {
    use qsguard::Policy;
    let mut report = Report::new("query", &lossy(input), Verdict::Consistent, "");
    for (reader, policy) in [("Go net/url", Policy::go()), ("Python parse_qs", Policy::python()), ("Node URLSearchParams", Policy::node())] {
        let parsed = qsguard::parse(input, policy);
        let mut pairs: Vec<String> = parsed
            .pairs
            .iter()
            .map(|(k, v)| format!("{}={}", crate::report::visible(&qsguard::to_string_lossy(k), 40), crate::report::visible(&qsguard::to_string_lossy(v), 40)))
            .collect();
        if pairs.is_empty() {
            pairs.push("(no parameters)".to_string());
        }
        let mut result = pairs.join("  ");
        if parsed.rejected_semicolon {
            result.push_str("  + error: invalid semicolon separator");
        }
        report.readings.push(Reading { reader: reader.into(), result });
    }
    for h in qsguard::hazards(input) {
        report.push(finding("query", &format!("{h:?}"), None));
    }
    if qsguard::diverges(input) || disagrees(&report) {
        report.verdict = Verdict::Divergent;
        report.summary = "Go, Python and Node do not see the same parameters.".to_string();
    } else {
        report.summary = "Go, Python and Node see the same parameters.".to_string();
    }
    Ok(report)
}

// ---- image -------------------------------------------------------------------

fn image(input: &[u8]) -> Result<Report, String> {
    let text = text("image", input)?;
    let mut report = Report::new("image", text, Verdict::Consistent, "");
    match imgref::normalize(text) {
        Ok(reference) => {
            for h in imgref::hazards(text) {
                report.push(finding("image", &format!("{h:?}"), None));
            }
            if disagrees(&report) {
                // No respelling helps here: the tools differ on the reference itself.
                report.verdict = Verdict::Divergent;
                report.summary = "Container tools do not resolve this reference the same way.".to_string();
            } else {
                report.summary = format!("Resolves to {}.", reference.canonical());
                report.canonical = Some(reference.canonical());
            }
        }
        Err(e) => {
            report.verdict = Verdict::Rejected;
            report.summary = format!("Not a valid image reference for distribution and containerd ({}).", crate::words(&e));
        }
    }
    Ok(report)
}

// ---- version -----------------------------------------------------------------

fn version(input: &[u8]) -> Result<Report, String> {
    use verdiff::Ecosystem;
    let text = text("version", input)?;
    let mut report = Report::new("version", text, Verdict::Consistent, "");
    // Go spells every version with a leading "v"; the engine's Go rule takes
    // the version with or without it (npm and PyPI tolerate the prefix too),
    // so all three are compared on the string as written.
    let readings = [
        ("SemVer 2.0.0 (node-semver)", verdiff::accepts(Ecosystem::Semver, text)),
        ("PEP 440 (Python packaging)", verdiff::accepts(Ecosystem::Pep440, text)),
        ("Go modules (x/mod/semver, with its v prefix)", verdiff::accepts(Ecosystem::Go, text)),
    ];
    for (reader, ok) in readings {
        report.readings.push(Reading { reader: reader.into(), result: if ok { "valid" } else { "invalid" }.to_string() });
    }
    let accepted = readings.iter().filter(|(_, ok)| *ok).count();
    if accepted != 0 && accepted != readings.len() {
        report.push(finding("version", "AcceptanceDiverges", None));
    }
    for h in verdiff::hazards(text) {
        let debug = format!("{h:?}");
        if debug != "AcceptanceDiverges" {
            report.push(finding("version", &debug, None));
        }
    }
    if disagrees(&report) {
        report.verdict = Verdict::Divergent;
        report.summary = "Package ecosystems do not agree on what this version string means.".to_string();
    } else if accepted == 0 {
        report.verdict = Verdict::Rejected;
        report.summary = "No ecosystem accepts this as a version.".to_string();
    } else {
        report.summary = "SemVer, PEP 440 and Go modules all accept this version string.".to_string();
    }
    Ok(report)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(kind: &str, input: &str) -> Report {
        check(kind, input.as_bytes()).expect("known kind, text input")
    }

    fn rules_of(report: &Report) -> Vec<&str> {
        report.findings.iter().map(|f| f.rule.as_str()).collect()
    }

    #[test]
    fn every_example_shows_a_disagreement() {
        for kind in KINDS {
            let report = run(kind.name, kind.example);
            assert_eq!(report.verdict, Verdict::Divergent, "{} example {:?}: {}", kind.name, kind.example, report.summary);
            assert!(!report.findings.is_empty(), "{}", kind.name);
        }
    }

    #[test]
    fn every_finding_of_an_example_is_documented() {
        for kind in KINDS {
            for f in run(kind.name, kind.example).findings {
                assert!(rules::find(&f.rule).is_some(), "{} has no entry in rules.rs", f.rule);
            }
        }
    }

    #[test]
    fn plain_values_are_consistent() {
        for (kind, input) in [
            ("url", "https://example.com/path?q=1"),
            ("ip", "93.184.216.34"),
            ("ip", "2001:db8::1"),
            ("ip", "example.com"),
            ("domain", "example.com"),
            ("domain", "bücher.example"),
            ("content-type", "text/html; charset=utf-8"),
            ("data-url", "data:text/plain,hello"),
            ("cookie", "sid=abc; theme=dark"),
            ("base64", "aGVsbG8="),
            ("hex", "deadbeef"),
            ("int", "42"),
            ("float", "1.5"),
            ("percent", "a%20b"),
            ("json", "{\"a\":[1,2.5,\"x\"]}"),
            ("query", "a=1&b=2"),
            ("image", "ghcr.io/owner/app:1.2.3"),
            ("version", "1.2.3"),
        ] {
            let report = run(kind, input);
            assert_eq!(report.verdict, Verdict::Consistent, "{kind} {input:?}: {}", report.summary);
            assert!(!disagrees(&report), "{kind} {input:?}: {:?}", rules_of(&report));
        }
    }

    #[test]
    fn json_nested_deeper_than_the_engine_reads_is_not_checked() {
        let nested = |levels: usize, inside: &str| format!("{}{inside}{}", "[".repeat(levels), "]".repeat(levels));
        // The engine reads 128 arrays and objects open at once, with or without a value inside.
        assert_eq!(run("json", &nested(128, "1")).verdict, Verdict::Consistent);
        assert_eq!(run("json", &nested(128, "")).verdict, Verdict::Consistent);
        assert_eq!(run("json", &nested(128, "9007199254740993")).verdict, Verdict::Divergent);
        for document in [nested(129, "1"), nested(129, ""), nested(130, ""), "[".repeat(129), nested(1_000, "1"), nested(3_000_000, ""), "{\"a\":".repeat(200) + "1" + &"}".repeat(200), nested(200, "NaN"), format!("[NaN,{}]", nested(200, "1")), "[".repeat(3_000_000)] {
            let report = run("json", &document);
            assert_eq!(report.verdict, Verdict::NotChecked, "{:.40}: {}", document, report.summary);
            assert_eq!(rules_of(&report), ["json/not-checked"]);
            assert_eq!(report.findings[0].message, "not checked: nested deeper than 128 levels");
            assert!(rules::find("json/not-checked").is_some_and(|rule| rule.detail.contains("10,000 levels")));
            assert!(report.canonical.is_none());
            for level in [Severity::Low, Severity::Medium, Severity::High] {
                assert!(report.fails(level), "what was not compared passes at no level");
            }
        }
        // Never closed and not that deep: nobody reads it.
        assert_eq!(run("json", &"[".repeat(128)).verdict, Verdict::Rejected);
        // A literal only Python reads, as deep as the engine goes, is compared
        // like any other value there: taking it for a value adds no level.
        for literal in ["NaN", "Infinity", "-Infinity"] {
            let report = run("json", &nested(128, literal));
            assert_eq!((report.verdict, rules_of(&report)), (Verdict::Divergent, vec!["json/nan-infinity-literal"]), "{literal}");
            assert_eq!(run("json", &nested(129, literal)).verdict, Verdict::NotChecked, "{literal}");
        }
        for nobody_reads in ["-NaN", "1NaN", "NaN1", "NaN NaN", "+Infinity"] {
            assert_eq!(run("json", &nested(128, nobody_reads)).verdict, Verdict::Rejected, "{nobody_reads}");
        }
    }

    #[test]
    fn json_only_python_reads_is_told_from_json_nobody_reads() {
        // NaN, Infinity and -Infinity where a value stands: Python's json reads them.
        for document in ["NaN", "[NaN]", "-Infinity", " Infinity\n", "[NaN,Infinity,-Infinity]", "{\"a\":NaN,\"b\":9007199254740993}", "{\"a\":[1e999,-Infinity]}"] {
            let report = run("json", document);
            assert_eq!(report.verdict, Verdict::Divergent, "{document}");
            assert_eq!(rules_of(&report), ["json/nan-infinity-literal"], "{document}");
        }
        // Anywhere else Python refuses them like everybody else.
        for document in ["NaN1", "1NaN", "[1NaN]", "-NaN", "+Infinity", "[1.NaN]", "[1e+NaN]", "[1-Infinity]", "--Infinity", "- Infinity", "{NaN:1}", "{\"a\":NaN,}", "NaNNaN", "[NaN Infinity]", "nan", "[NaN] //x", "[\"a\"NaN]", "[NaN[]]", "-Infinity1"] {
            let report = run("json", document);
            assert_eq!(report.verdict, Verdict::Rejected, "{document}: {}", report.summary);
            assert!(report.findings.is_empty(), "{document}");
        }
    }

    #[test]
    fn json_that_is_not_utf8_is_not_checked() {
        // Go reads these (U+FFFD for the wrong byte), Python refuses the bytes.
        for document in [&b"[\"a\xffb\"]"[..], b"{\"k\":\"\xe2\x82\"}", b"[\"\xff\",9007199254740993]"] {
            let report = check("json", document).unwrap();
            assert_eq!(report.verdict, Verdict::NotChecked, "{document:?}");
            assert_eq!(report.findings[0].message, "not checked: the value is not UTF-8 text");
            assert!(report.canonical.is_none());
        }
        // A wrong byte outside a string: nobody reads that.
        assert_eq!(check("json", b"[1,\xff2]").unwrap().verdict, Verdict::Rejected);
        assert_eq!(check("json", b"\xff").unwrap().verdict, Verdict::Rejected);
    }

    #[test]
    fn nonsense_is_rejected() {
        for (kind, input) in [("url", "not a url"), ("ip", "exa mple"), ("domain", "a..b"), ("data-url", "http://x/"), ("base64", "!"), ("hex", "xyz!"), ("int", "abc"), ("float", "abc"), ("json", "{"), ("image", "UPPER/Case:tag:tag"), ("version", "not-a-version")] {
            let report = run(kind, input);
            assert_ne!(report.verdict, Verdict::Consistent, "{kind} {input:?}: {}", report.summary);
        }
    }

    #[test]
    fn url_reports_who_reads_what() {
        let report = run("url", "http://127.0.0.1:80\\@example.com/");
        assert_eq!(report.readings.len(), 5);
        assert!(rules_of(&report).contains(&"url/host-mismatch"), "{:?}", rules_of(&report));
        assert!(report.canonical.is_none());
        let clean = run("url", "HTTPS://Example.COM:443/a");
        assert_eq!(clean.canonical.as_deref(), Some("https://example.com/a"));
    }

    #[test]
    fn url_outside_the_proven_subset_is_a_note_not_a_failure() {
        let report = run("url", "https://user@example.com/");
        assert_eq!(report.verdict, Verdict::Consistent);
        assert_eq!(rules_of(&report), ["url/outside-proven-subset"]);
    }

    #[test]
    fn base64_verdicts() {
        let differential = run("base64", "aGk=aGk=");
        assert_eq!(differential.verdict, Verdict::Divergent);
        assert_eq!(differential.findings[0].rule, "base64/differential");
        assert_eq!(differential.readings.len(), 25);

        let sloppy = run("base64", "aGl=");
        assert_eq!(sloppy.verdict, Verdict::Divergent);
        assert_eq!(sloppy.findings[0].rule, "base64/non-canonical");
        assert_eq!(sloppy.canonical.as_deref(), Some("aGk="));

        let jwt_segment = run("base64", "eyJhbGciOiJIUzI1NiJ9");
        assert_eq!(jwt_segment.verdict, Verdict::Consistent);
    }

    #[test]
    fn docker_hub_shorthand_is_a_note() {
        let report = run("image", "nginx:1.25");
        assert_eq!(report.verdict, Verdict::Consistent);
        assert_eq!(report.canonical.as_deref(), Some("docker.io/library/nginx:1.25"));
        assert!(report.findings.iter().all(|f| f.severity == Severity::Low));
        assert!(!report.findings.is_empty());
    }

    #[test]
    fn the_c_library_dials_what_strict_parsers_refuse() {
        for input in ["0177.0.0.1", "0x7f.1", "2130706433", "127.1"] {
            let report = run("ip", input);
            assert_eq!(report.verdict, Verdict::Divergent, "{input}");
            assert_eq!(report.findings[0].rule, "ip/legacy-form", "{input}");
            assert_eq!(report.readings[0].result, "not an IP address", "{input}");
            assert_eq!(report.readings[1].result, "reads 127.0.0.1", "{input}");
            assert_eq!(report.readings[2].result, "dials 127.0.0.1", "{input}");
        }
        // Loopback written strictly: everyone agrees, and it is still worth a note.
        let loopback = run("ip", "127.0.0.1");
        assert_eq!(loopback.verdict, Verdict::Consistent);
        assert_eq!(rules_of(&loopback), ["ip/not-public"]);
        assert_eq!(run("ip", "169.254.169.254").findings[0].message, "169.254.169.254 is link local, not a public address");
    }

    #[test]
    fn a_url_parser_reads_an_address_the_resolver_does_not() {
        // Trailing dot, IDNA-mapped digits, percent-encoded digits.
        for input in ["127.0.0.1.", "\u{2460}\u{2461}\u{2466}.0.0.1", "\u{ff11}\u{ff12}\u{ff17}.0.0.1", "%31%32%37.0.0.1"] {
            let report = run("ip", input);
            assert_eq!(report.verdict, Verdict::Divergent, "{input}");
            assert_eq!(rules_of(&report), ["ip/url-parser-address"], "{input}");
            assert_eq!(report.findings[0].message, "a WHATWG URL parser reads 127.0.0.1; the C library asks DNS for the name", "{input}");
        }
        // A name that ends in a number and is no address for anyone.
        let report = run("ip", "1.2.3.4.5");
        assert_eq!(report.verdict, Verdict::Divergent);
        assert_eq!(rules_of(&report), ["ip/numeric-name"]);
        // A zone id is not URL syntax; the readers that accept it agree.
        let zoned = run("ip", "fe80::1%eth0");
        assert_eq!(zoned.verdict, Verdict::Consistent);
        assert_eq!(zoned.readings[1].result, "rejects (invalid IPv6 address)");
        // An address every layer reads the same way.
        let plain = run("ip", "2606:4700:4700::1111");
        assert_eq!(plain.verdict, Verdict::Consistent);
        assert!(plain.readings.iter().take(5).all(|r| r.result.ends_with("2606:4700:4700::1111")), "{:?}", plain.readings);
        assert_eq!(run("ip", "[::1]").summary, "Brackets are URL syntax: check the address inside them, or the whole URL with `proofkit check url`.");
    }

    #[test]
    fn one_name_two_hosts() {
        let report = run("domain", "faß.de");
        assert_eq!(report.verdict, Verdict::Divergent);
        assert_eq!(report.findings[0].rule, "domain/different-ascii");
        assert_eq!(report.readings[0].result, "xn--fa-hia.de");
        assert_eq!(report.readings[4].result, "fass.de");
        assert_eq!(run("domain", "BÜCHER.example").canonical.as_deref(), Some("xn--bcher-kva.example"));
    }

    #[test]
    fn repeated_cookie_names_split_the_stacks() {
        let report = run("cookie", "a=1; a=2");
        assert_eq!(rules_of(&report), ["cookie/resolution"]);
        let first: Vec<&str> = report.readings.iter().filter(|r| r.result == "a=1").map(|r| r.reader.as_str()).collect();
        let last: Vec<&str> = report.readings.iter().filter(|r| r.result == "a=2").map(|r| r.reader.as_str()).collect();
        assert_eq!(first, ["go", "werkzeug", "node-cookie-0.7", "node-cookie-2", "rack", "tomcat", "php"]);
        assert_eq!(last, ["python", "django", "rust-cookie"]);
    }

    #[test]
    fn a_v_prefix_is_how_go_writes_versions_not_a_disagreement() {
        for input in ["1.2.3", "v1.2.3", "v1.2.3-rc.1"] {
            let report = run("version", input);
            assert_eq!(report.verdict, Verdict::Consistent, "{input}: {:?}", rules_of(&report));
            assert!(report.readings.iter().all(|r| r.result == "valid"), "{input}");
        }
        // PEP 440 has no such thing as a dotted alphanumeric pre-release pair.
        assert_eq!(rules_of(&run("version", "v1.0.0-alpha.beta")), ["version/acceptance-diverges"]);
        assert_eq!(run("version", "vv1.2.3").verdict, Verdict::Rejected);
    }

    #[test]
    fn binary_input_is_a_usage_error_for_text_kinds() {
        assert!(check("url", &[0xff, 0xfe]).is_err());
        assert!(check("hex", &[0xff, 0xfe]).is_ok());
        assert!(check("nope", b"x").is_err());
    }
}
