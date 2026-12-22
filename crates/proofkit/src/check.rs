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
    Kind {
        name: "email",
        about: "which mailbox each library reads in an email address",
        readers: "Python email.utils and email-validator, Django, Go net/mail, validator.js, PHP filter_var, Jakarta Mail, Ruby URI::MailTo, Chromium <input type=email>",
        example: "alice@example.org)<bob@example.org>",
        run: email,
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
    use crate::scan::{json_behind_marks, json_deep_message, json_reading, JsonReading};
    use jsonguard::Hazard;
    // Text that is not UTF-8 is read as the readers that decode it anyway
    // read it, with U+FFFD where a byte is wrong.
    let text = String::from_utf8_lossy(input);
    let utf8 = matches!(text, std::borrow::Cow::Borrowed(_));
    let mut report = Report::new("json", &text, Verdict::Consistent, "");
    // The engine does not read this, and the parsers it models may: the
    // answer is that nothing was compared, never that the document is fine
    // or that it is refused.
    let not_checked = |report: &mut Report, why: &str, summary: &str| {
        report.push(Finding { rule: "json/not-checked".to_string(), severity: Severity::Medium, message: format!("not checked: {why}"), line: None });
        report.verdict = Verdict::NotChecked;
        report.summary = summary.to_string();
    };
    // Any depth is read: whether Go, Python and JavaScript all go that deep
    // is a hazard of the engine's (json/deep-nesting).
    match json_reading(text.as_bytes()) {
        JsonReading::Invalid(_) => {
            // Not JSON as it stands. Some readers may decode it first.
            let hazards = jsonguard::hazards(input);
            if hazards.contains(&Hazard::ByteOrderMark) {
                // What they read then is a document like any other.
                for behind in json(json_behind_marks(input))?.findings {
                    report.push(behind);
                }
                report.push(finding("json", "ByteOrderMark", None));
                report.verdict = Verdict::Divergent;
                report.summary = "Some readers drop the byte order mark at its start and read what follows, others refuse the document.".to_string();
            } else if hazards.contains(&Hazard::Utf16OrUtf32) {
                report.push(finding("json", "Utf16OrUtf32", None));
                report.verdict = Verdict::Divergent;
                report.summary = "Python's json module decodes these bytes as UTF-16 or UTF-32 and reads JSON from them; Go and JavaScript do not.".to_string();
            } else {
                report.verdict = Verdict::Rejected;
                report.summary = "Not valid JSON (RFC 8259).".to_string();
            }
        }
        JsonReading::Strict | JsonReading::PythonOnly if !utf8 => not_checked(
            &mut report,
            "the value is not UTF-8 text",
            "The bytes are not UTF-8. Readers differ on that alone (Go puts U+FFFD where a byte in a string is wrong, Python's json module refuses the bytes); nothing else was compared.",
        ),
        JsonReading::Strict => {
            for hazard in jsonguard::hazards(input) {
                let message = (hazard == Hazard::DeepNesting).then(|| json_deep_message(input));
                report.push(finding("json", &format!("{hazard:?}"), message));
            }
            if disagrees(&report) {
                report.verdict = Verdict::Divergent;
                let only_deep = report.findings.iter().filter(|f| f.severity > Severity::Low).all(|f| f.rule == "json/deep-nesting");
                report.summary = if only_deep {
                    "Valid JSON, nested deeper than Go, Python and JavaScript all read: some of them refuse it."
                } else {
                    "Go, Python and JavaScript do not read the same value from this document."
                }
                .to_string();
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
            // And not every Python goes this deep.
            if jsonguard::nesting(input) > jsonguard::NESTING_ALL_READ {
                report.push(finding("json", "DeepNesting", Some(json_deep_message(input))));
            }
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

// ---- email -------------------------------------------------------------------

/// The longest address the readers are run on. SMTP carries 256 octets of
/// address (RFC 5321 section 4.5.3.1.3); a header mailbox with a display name
/// and comments is longer, and none that a person wrote comes near this.
/// Past it the libraries have limits of their own that the models do not
/// carry (Django stops at 320 characters), so a longer value is reported as
/// not checked. The engine needs no limit for its own sake: it reads
/// comments and groups nested to any depth without a call for each.
pub(crate) const EMAIL_MAX_BYTES: usize = 1024;

/// A library as a row of the table names it, and as a finding does.
fn email_reader(model: emailguard::models::Model) -> (&'static str, &'static str) {
    use emailguard::models::Model as M;
    match model {
        M::Python => ("Python email.utils.parseaddr", "Python"),
        M::PythonLegacy => ("Python parseaddr before the CVE-2023-27043 fix", "Python before the fix"),
        M::EmailValidator => ("Python email-validator", "email-validator"),
        M::Django => ("Django EmailValidator", "Django"),
        M::Go => ("Go net/mail", "Go"),
        M::ValidatorJs => ("validator.js isEmail", "validator.js"),
        M::Php => ("PHP filter_var", "PHP"),
        M::PhpUnicode => ("PHP filter_var with FILTER_FLAG_EMAIL_UNICODE", "PHP with the Unicode flag"),
        M::Jakarta => ("Jakarta Mail InternetAddress", "Jakarta Mail"),
        M::JakartaValidate => ("Jakarta Mail InternetAddress.validate()", "Jakarta Mail validate()"),
        M::Ruby => ("Ruby URI::MailTo", "Ruby"),
        M::Chromium => ("Chromium <input type=email>", "Chromium"),
    }
}

fn email(input: &[u8]) -> Result<Report, String> {
    use emailguard::desync::{self, Verdict as V};
    use emailguard::hazards::Severity as S;
    use emailguard::models::Reading as R;
    use emailguard::{html, rfc5321, rfc5322};
    let text = text("email", input)?;
    if text.len() > EMAIL_MAX_BYTES {
        let summary = format!("Longer than the {EMAIL_MAX_BYTES} bytes proofkit compares. SMTP carries 256 octets of address, and libraries differ on what they do with more; the readers were not run.");
        let mut report = Report::new("email", text, Verdict::NotChecked, summary);
        report.push(Finding { rule: "email/not-checked".into(), severity: Severity::Medium, message: format!("not checked: longer than {EMAIL_MAX_BYTES} bytes"), line: None });
        return Ok(report);
    }
    let analysis = desync::analyze(text);
    let mut report = Report::new("email", text, Verdict::Consistent, "");
    let mailbox = |local: &str, domain: Option<&str>| match domain {
        Some(domain) => format!("local part \"{}\", domain \"{}\"", crate::report::visible(local, 80), crate::report::visible(domain, 80)),
        None => format!("local part \"{}\", no domain", crate::report::visible(local, 80)),
    };
    let names = |models: &[emailguard::models::Model]| models.iter().map(|&model| email_reader(model).1).collect::<Vec<_>>().join(", ");

    // Who reads what: the twelve libraries, then the three grammars.
    let (mut accepting, mut rejecting, mut left_out) = (0, 0, Vec::new());
    for view in &analysis.views {
        let result = match (&view.reading, &view.local) {
            (R::Accept(_), Some(local)) => {
                accepting += 1;
                let again = if view.stable == Some(false) { "; parsed again, its answer is another mailbox" } else { "" };
                format!("{}{again}", mailbox(local, view.domain.as_deref()))
            }
            (R::Unmodeled, _) => {
                left_out.push(view.model);
                "not compared: the model does not cover this input".to_string()
            }
            _ => {
                rejecting += 1;
                "rejects".to_string()
            }
        };
        report.readings.push(Reading { reader: email_reader(view.model).0.into(), result });
    }
    let smtp = rfc5321::parse_mailbox(text, rfc5321::Options::default());
    // Each grammar answers in words of its own, so that the table keeps the
    // three apart from each other and from the libraries.
    let smtp_reading = match &smtp {
        Ok(_) => "a valid Mailbox".to_string(),
        Err(_) if rfc5321::parse_mailbox(text, rfc5321::Options { smtputf8: true, ..Default::default() }).is_ok() => "a valid Mailbox only with SMTPUTF8 (RFC 6531)".to_string(),
        Err(error) => format!("not a Mailbox: {error}"),
    };
    report.readings.push(Reading { reader: "RFC 5321 (what SMTP carries)".into(), result: smtp_reading });
    let header = |utf8: bool| {
        let options = rfc5322::Options { obsolete: true, utf8 };
        match rfc5322::parse_addr_spec(text, options) {
            Ok(address) => Some(if address.obsolete { "an addr-spec in the obsolete syntax" } else { "an addr-spec" }),
            Err(_) => rfc5322::parse_mailbox(text, options).ok().map(|mailbox| if mailbox.addr.obsolete { "a mailbox in the obsolete syntax" } else { "a mailbox (a display name or angle brackets around the address)" }),
        }
    };
    let header_reading = match (header(false), header(true)) {
        (Some(form), _) => form.to_string(),
        (None, Some(form)) => format!("{form}, only with UTF-8 headers (RFC 6532)"),
        (None, None) => "neither an addr-spec nor a mailbox".to_string(),
    };
    report.readings.push(Reading { reader: "RFC 5322 (a message header)".into(), result: header_reading });
    report.readings.push(Reading { reader: "HTML Standard".into(), result: if html::is_valid_email(text) { "a valid email address" } else { "not a valid email address" }.to_string() });

    // Where the libraries part ways.
    match analysis.verdict() {
        V::DomainSplit => {
            let domains: Vec<String> = analysis.domains().iter().map(|(domain, models)| format!("{} ({})", domain.map_or("no domain".to_string(), |d| format!("\"{}\"", crate::report::visible(d, 80))), names(models))).collect();
            report.push(finding("email", "DomainSplit", Some(format!("different domains: {}", domains.join("; ")))));
        }
        V::LocalSplit => {
            let mailboxes: Vec<String> = analysis.mailboxes().iter().map(|((local, _), models)| format!("\"{}\" ({})", crate::report::visible(local, 80), names(models))).collect();
            report.push(finding("email", "LocalSplit", Some(format!("different local parts: {}", mailboxes.join("; ")))));
        }
        V::Agree | V::Rejected => {}
    }
    let unstable = analysis.unstable();
    if !unstable.is_empty() {
        report.push(finding("email", "UnstableReparse", Some(format!("{}: the address it returns is another mailbox when it parses that address again", names(&unstable)))));
    }
    if accepting > 0 && rejecting > 0 {
        let rejects: Vec<emailguard::models::Model> = analysis.views.iter().filter(|view| view.reading == R::Reject).map(|view| view.model).collect();
        report.push(finding("email", "AcceptanceDiverges", Some(format!("{accepting} of {} libraries accept it; rejected by {}", accepting + rejecting, names(&rejects)))));
    }
    // What mail software is known to route, rewrite or show in its own way.
    let mut seen = Vec::new();
    for hazard in emailguard::hazards::scan(text) {
        if seen.contains(&hazard.kind) {
            continue;
        }
        seen.push(hazard.kind);
        let severity = match hazard.kind.severity() {
            S::Low => Severity::Low,
            S::Medium => Severity::Medium,
            S::High => Severity::High,
        };
        report.push(Finding { rule: format!("email/{}", hazard.kind.name()), severity, message: format!("{} (byte {})", hazard.kind.describe(), hazard.at), line: None });
    }
    if !left_out.is_empty() {
        // Each reader with what its own model covers: two readers are left
        // out for different reasons more often than for the same one.
        let mut by_scope: Vec<(&str, Vec<emailguard::models::Model>)> = Vec::new();
        for &model in &left_out {
            let scope = model.scope().unwrap_or("other input");
            match by_scope.iter_mut().find(|(known, _)| *known == scope) {
                Some((_, models)) => models.push(model),
                None => by_scope.push((scope, vec![model])),
            }
        }
        let said: Vec<String> = by_scope
            .iter()
            .map(|(scope, models)| match models.len() {
                1 => format!("{} was not compared: its model covers {scope}", names(models)),
                _ => format!("{} were not compared: their models cover {scope}", names(models)),
            })
            .collect();
        report.push(finding("email", "ReaderNotModelled", Some(said.join("; "))));
    }

    let compared = accepting + rejecting;
    let count = |n: usize| match n {
        12 => "twelve".to_string(),
        11 => "eleven".to_string(),
        n => n.to_string(),
    };
    if accepting == 0 {
        report.verdict = Verdict::Rejected;
        report.summary = format!("None of the {} libraries compared accepts this as an email address.", count(compared));
    } else if disagrees(&report) {
        report.verdict = Verdict::Divergent;
        report.summary = match analysis.verdict() {
            V::DomainSplit => "Libraries read different domains in this address: a check on one is not a check on where the mail goes.",
            V::LocalSplit => "Libraries read different mailboxes of the same domain in this address.",
            _ if !unstable.is_empty() => "A parser hands back an address that it reads as another mailbox when it parses it again.",
            _ if rejecting > 0 => "Some libraries accept this address and others reject it.",
            _ => "The libraries compared here agree; mail software is known to route, rewrite or show this address in its own way.",
        }
        .to_string();
    } else {
        report.summary = format!("The {} libraries compared accept this address and read the same mailbox.", count(compared));
        // The preferred form of RFC 5321, and the domain in lowercase: every
        // library here compares domains without regard to case. What a
        // library that was left out makes of the address is not known, and
        // then no spelling is known to be everyone's.
        report.canonical = smtp.ok().filter(|_| left_out.is_empty()).map(|mailbox| {
            let preferred = mailbox.canonical();
            match preferred.rfind('@') {
                Some(at) => format!("{}{}", &preferred[..at], preferred[at..].to_ascii_lowercase()),
                None => preferred,
            }
        });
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
            ("email", "user.name+tag@example.com"),
        ] {
            let report = run(kind, input);
            assert_eq!(report.verdict, Verdict::Consistent, "{kind} {input:?}: {}", report.summary);
            assert!(!disagrees(&report), "{kind} {input:?}: {:?}", rules_of(&report));
        }
    }

    #[test]
    fn email_names_who_reads_which_mailbox() {
        // Everybody, and the same mailbox.
        let report = run("email", "User.Name+tag@Example.COM");
        assert_eq!(report.verdict, Verdict::Consistent);
        assert!(report.findings.is_empty());
        assert_eq!(report.readings.len(), 15, "twelve libraries and three grammars");
        assert_eq!(report.readings.iter().filter(|r| r.result == "local part \"User.Name+tag\", domain \"example.com\"").count(), 12);
        assert_eq!(report.canonical.as_deref(), Some("User.Name+tag@example.com"));
        assert_eq!(report.summary, "The twelve libraries compared accept this address and read the same mailbox.");

        // CVE-2023-27043: Python before the fix takes an address out of what is none.
        let report = run("email", "alice@example.org)<bob@example.org>");
        assert_eq!(report.verdict, Verdict::Divergent);
        assert_eq!(rules_of(&report), ["email/acceptance-diverges", "email/comment", "email/angle-bracket"]);
        let before_the_fix = report.readings.iter().find(|r| r.reader == "Python parseaddr before the CVE-2023-27043 fix").expect("a row for it");
        assert_eq!(before_the_fix.result, "local part \"alice\", domain \"example.org\"");
        assert_eq!(report.readings.iter().filter(|r| r.result == "rejects").count(), 11);
        assert!(report.findings[0].message.starts_with("1 of 12 libraries accept it; rejected by Python, email-validator, Django, Go,"), "{}", report.findings[0].message);
        assert!(report.canonical.is_none());

        // PortSwigger's "splitting the email atom": no domain for the one that reads it.
        let report = run("email", "collab%psres.net(@example.com");
        assert!(report.readings.iter().any(|r| r.result == "local part \"collab%psres.net\", no domain"));
        assert_eq!((report.findings[0].rule.as_str(), report.findings[0].severity), ("email/percent-hack", Severity::High));
        assert!(report.findings[0].message.ends_with("(byte 6)"), "{}", report.findings[0].message);

        // A role name: email-validator hands it back in lowercase.
        let report = run("email", "INFO@example.com");
        assert_eq!(rules_of(&report), ["email/local-split"]);
        assert!(report.findings[0].message.ends_with("\"info\" (email-validator)"), "{}", report.findings[0].message);
        assert_eq!(report.summary, "Libraries read different mailboxes of the same domain in this address.");

        // Go hands back the local part without its quotes, and does not read that.
        let report = run("email", "\"Fred Bloggs\"@example.com");
        assert_eq!(rules_of(&report), ["email/unstable-reparse", "email/acceptance-diverges", "email/quoted-local"]);
        assert!(report.findings[0].message.starts_with("Go: "));
        assert!(report.readings.iter().any(|r| r.reader == "RFC 5321 (what SMTP carries)" && r.result == "a valid Mailbox"));
        assert!(report.readings.iter().any(|r| r.reader == "RFC 5322 (a message header)" && r.result == "an addr-spec"));
        assert!(report.readings.iter().any(|r| r.reader == "HTML Standard" && r.result == "not a valid email address"));

        // What a header holds: the parsers take the address out, the validators refuse.
        let report = run("email", "John Doe <jdoe@example.com>");
        assert_eq!(report.readings.iter().filter(|r| r.result == "local part \"jdoe\", domain \"example.com\"").count(), 5);
        assert!(report.readings.iter().any(|r| r.reader == "RFC 5322 (a message header)" && r.result.starts_with("a mailbox")));
        assert!(report.readings.iter().any(|r| r.reader == "RFC 5321 (what SMTP carries)" && r.result.starts_with("not a Mailbox: ")));

        // Nobody.
        for nothing in ["", "@", "a@b@c", "<>"] {
            let report = run("email", nothing);
            assert_eq!(report.verdict, Verdict::Rejected, "{nothing:?}");
            assert_eq!(report.summary, "None of the twelve libraries compared accepts this as an email address.");
        }

        // One library is not modelled outside plain ASCII, and the report says so.
        let report = run("email", "user@xn--bcher-kva.de");
        assert_eq!(report.verdict, Verdict::Consistent);
        assert_eq!(rules_of(&report), ["email/punycode", "email/reader-not-modelled"]);
        assert!(report.summary.starts_with("The eleven libraries compared accept"));
        assert!(report.readings.iter().any(|r| r.reader == "Python email-validator" && r.result.starts_with("not compared")));
        assert!(report.findings[1].message.ends_with("email-validator was not compared: its model covers ASCII inputs without \"xn--\" (Unicode input goes through NFC and IDNA 2008)"), "{}", report.findings[1].message);
        // So there is no spelling to offer: of INFO@xn--bcher-kva.example
        // email-validator 2.4 makes info@bücher.example, and it refuses
        // user@xn--a.com.
        for one_left_out in ["user@xn--bcher-kva.de", "INFO@xn--bcher-kva.example", "user@xn--a.com"] {
            let report = run("email", one_left_out);
            assert_eq!((report.verdict, report.canonical), (Verdict::Consistent, None), "{one_left_out}");
        }
        // Readers left out for different reasons: each with what its own model covers.
        let report = run("email", &format!("{}x{}é@example.com", "(".repeat(101), ")".repeat(101)));
        let said = &report.findings.iter().find(|finding| finding.rule == "email/reader-not-modelled").expect("three readers are left out").message;
        assert!(said.contains("were not compared: their models cover comments and groups nested at most 100 deep"), "{said}");
        assert!(said.contains("; email-validator was not compared: its model covers ASCII inputs"), "{said}");
        assert_eq!(report.readings.iter().filter(|r| r.result.starts_with("not compared")).count(), 3);
        let report = run("email", "é@example.com");
        assert!(report.readings.iter().any(|r| r.result == "a valid Mailbox only with SMTPUTF8 (RFC 6531)"));
        assert!(report.readings.iter().any(|r| r.result == "an addr-spec, only with UTF-8 headers (RFC 6532)"));
        assert!(text("email", b"\xff@example.com").is_err());
    }

    #[test]
    fn email_longer_than_the_libraries_are_run_on_is_not_checked() {
        let padded = |bytes: usize| format!("{}@example.com", "a".repeat(bytes - "@example.com".len()));
        assert_ne!(run("email", &padded(EMAIL_MAX_BYTES)).verdict, Verdict::NotChecked);
        // One byte more; and what the engine would go one level down for with every byte.
        for long in [padded(EMAIL_MAX_BYTES + 1), format!("{}a@b.c", "(".repeat(3_000_000)), format!("{}a@b.c;", "a:".repeat(1_000_000))] {
            let report = run("email", &long);
            assert_eq!(report.verdict, Verdict::NotChecked, "{} bytes", long.len());
            assert_eq!(rules_of(&report), ["email/not-checked"]);
            assert_eq!(report.findings[0].message, "not checked: longer than 1024 bytes");
            assert!(report.readings.is_empty() && report.canonical.is_none());
            for level in [Severity::Low, Severity::Medium, Severity::High] {
                assert!(report.fails(level), "what was not compared passes at no level");
            }
        }
        assert!(rules::find("email/not-checked").is_some_and(|rule| rule.detail.contains("1,024 bytes")));
    }

    #[test]
    fn every_email_hazard_of_the_engine_has_its_rule_and_its_severity() {
        use emailguard::hazards::{HazardKind, Severity as S};
        for kind in HazardKind::ALL {
            let id = format!("email/{}", kind.name());
            let rule = rules::find(&id).unwrap_or_else(|| panic!("{id} has no entry in rules.rs"));
            let severity = match kind.severity() {
                S::Low => Severity::Low,
                S::Medium => Severity::Medium,
                S::High => Severity::High,
            };
            assert_eq!(rule.severity, severity, "{id}");
        }
        for id in ["email/domain-split", "email/local-split", "email/unstable-reparse", "email/acceptance-diverges", "email/reader-not-modelled", "email/not-checked"] {
            assert!(rules::find(id).is_some(), "{id}");
        }
        // Six rules of the comparison and one for each hazard: nothing else is an email rule.
        assert_eq!(rules::RULES.iter().filter(|rule| rule.id.starts_with("email/")).count(), 6 + HazardKind::ALL.len());
    }

    #[test]
    fn json_is_compared_at_any_depth() {
        let nested = |levels: usize, inside: &str| format!("{}{inside}{}", "[".repeat(levels), "]".repeat(levels));
        let all_read = jsonguard::NESTING_ALL_READ;
        // Past the 128 levels the strict parser builds a value for, a
        // document is compared like any other.
        for levels in [128, 129, 1_000, all_read] {
            let report = run("json", &nested(levels, "1"));
            assert_eq!((report.verdict, rules_of(&report)), (Verdict::Consistent, vec![]), "{levels}");
            assert_eq!(run("json", &nested(levels, "")).verdict, Verdict::Consistent, "{levels}");
            assert_eq!(rules_of(&run("json", &nested(levels, "9007199254740993"))), ["json/unsafe-integer"], "{levels}");
            let report = run("json", &format!("{}1{}", "{\"a\":".repeat(levels), "}".repeat(levels)));
            assert_eq!(report.verdict, Verdict::Consistent, "{levels}");
        }
        // canonicalization (jcs) builds the value: up to 128 levels.
        assert_eq!(run("json", &nested(128, "1")).canonical, Some(nested(128, "1")));
        assert_eq!(run("json", &nested(129, "1")).canonical, None);
        // One level more than all three read is one that some of them refuse.
        for document in [nested(all_read + 1, "1"), nested(all_read + 1, ""), nested(3_000_000, "")] {
            let report = run("json", &document);
            assert_eq!((report.verdict, rules_of(&report)), (Verdict::Divergent, vec!["json/deep-nesting"]), "{:.40}", document);
            assert!(report.summary.starts_with("Valid JSON, nested deeper than"), "{}", report.summary);
            let levels = jsonguard::nesting(document.as_bytes());
            assert_eq!(report.findings[0].message, format!("nested {} levels deep, past the 9,998 that Go, Python and JavaScript all read", crate::scan::thousands(levels)));
            assert!(report.canonical.is_none());
            assert!(report.fails(Severity::Medium) && !report.fails(Severity::High));
        }
        let both = run("json", &nested(all_read + 1, "1e999"));
        assert_eq!(rules_of(&both), ["json/overflow", "json/deep-nesting"]);
        assert!(both.summary.starts_with("Go, Python and JavaScript do not read the same value"), "{}", both.summary);
        assert!(rules::find("json/deep-nesting").is_some_and(|rule| rule.severity == Severity::Medium && rule.detail.contains("10,000")));
        // Never closed, at any depth: nobody reads it.
        for levels in [128, 129, 3_000_000] {
            assert_eq!(run("json", &"[".repeat(levels)).verdict, Verdict::Rejected, "{levels}");
        }
        // A literal only Python reads is compared like any other value:
        // taking it for one adds no level. Past the depth all three read it
        // is up to the version whether Python goes that deep (CPython 3.14
        // does), so the document is not one nobody reads.
        for literal in ["NaN", "Infinity", "-Infinity"] {
            for levels in [128, 129, all_read] {
                let report = run("json", &nested(levels, literal));
                assert_eq!((report.verdict, rules_of(&report)), (Verdict::Divergent, vec!["json/nan-infinity-literal"]), "{literal} {levels}");
            }
            for deeper in [nested(all_read + 1, literal), format!("[{literal},{}]", nested(all_read, "1")), nested(1_000_000, literal)] {
                let report = run("json", &deeper);
                assert_eq!((report.verdict, rules_of(&report)), (Verdict::Divergent, vec!["json/nan-infinity-literal", "json/deep-nesting"]), "{literal}");
                assert!(report.findings[1].message.starts_with("nested ") && report.findings[1].message.contains("past the 9,998"), "{}", report.findings[1].message);
            }
        }
        for nobody_reads in ["-NaN", "1NaN", "NaN1", "NaN NaN", "+Infinity"] {
            assert_eq!(run("json", &nested(128, nobody_reads)).verdict, Verdict::Rejected, "{nobody_reads}");
            assert_eq!(run("json", &nested(1_000, nobody_reads)).verdict, Verdict::Rejected, "{nobody_reads}");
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
    fn json_that_some_readers_decode_first_is_divergent() {
        let mark = |document: &[u8]| [b"\xef\xbb\xbf", document].concat();
        let utf16 = |text: &str| text.encode_utf16().flat_map(u16::to_le_bytes).collect::<Vec<u8>>();
        for (document, rules) in [
            // Python's json (given the bytes), fetch and require drop the
            // mark; Go and JSON.parse of the decoded text refuse the document.
            (mark(b"{\"id\": 9007199254740993}"), &["json/unsafe-integer", "json/byte-order-mark"][..]),
            (mark(b"{\"a\": 1}"), &["json/byte-order-mark"]),
            (mark(b"[NaN]"), &["json/nan-infinity-literal", "json/byte-order-mark"]),
            // Two marks: fetch in Node still reads what follows.
            (mark(&mark(b"1")), &["json/byte-order-mark"]),
            // And a wrong byte in a string, which Node reads as U+FFFD.
            (mark(b"[\"caf\xe9\"]"), &["json/not-checked", "json/byte-order-mark"]),
            // Python's json decodes UTF-16 and UTF-32, with a mark of theirs or without.
            (utf16("{\"id\": 9007199254740993}"), &["json/utf16-or-utf32"]),
            (utf16("\u{feff}{\"a\": \"caf\u{e9}\"}"), &["json/utf16-or-utf32"]),
            ("[1]".chars().flat_map(|c| (c as u32).to_be_bytes()).collect(), &["json/utf16-or-utf32"]),
        ] {
            let report = check("json", &document).unwrap();
            assert_eq!((report.verdict, rules_of(&report)), (Verdict::Divergent, rules.to_vec()), "{document:x?}");
            assert!(report.canonical.is_none());
            assert!(report.fails(Severity::Medium));
            for finding in &report.findings {
                assert!(rules::find(&finding.rule).is_some(), "{} has no entry in rules.rs", finding.rule);
            }
        }
        // What nobody reads stays rejected: no JSON behind the mark, three
        // marks, NaN behind two (fetch refuses it), or bytes that Python,
        // the one that takes NaN, cannot decode.
        for document in [mark(b"{oops}"), mark(b""), mark(&mark(&mark(b"1"))), mark(&mark(b"[NaN]")), mark(b"[NaN,\"\xe9\"]"), utf16("{oops}"), b"\xff\xfe1".to_vec()] {
            let report = check("json", &document).unwrap();
            assert_eq!((report.verdict, rules_of(&report)), (Verdict::Rejected, vec![]), "{document:x?}");
        }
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
