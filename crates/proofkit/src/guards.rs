//! The HTTP-input layers: the host a connection dials, the domain a name
//! converts to, the type and charset of a response, the body of a `data:`
//! URL and the cookies of a request. Each is an adapter over one guard
//! engine, in the same shape as the kinds in [`crate::check`].

use crate::check::{disagrees, finding, lossy, text};
use crate::report::{show_bytes, visible, Finding, Reading, Report, Severity, Verdict};

fn note(rule: &str, severity: Severity, message: String) -> Finding {
    Finding { rule: rule.to_string(), severity, message, line: None }
}

/// Header bytes as text: one character per byte, as HTTP defines them.
fn latin1(bytes: &[u8]) -> String {
    visible(&bytes.iter().map(|&b| b as char).collect::<String>(), 120)
}

// ---- ip ----------------------------------------------------------------------

/// What a WHATWG URL parser makes of `text` as the host of an http URL, when
/// the string can stand there on its own: nothing in it ends the host
/// (`/ \ ? # @ :`), nothing is stripped before the host parser runs (spaces
/// and control characters), and brackets only come from `bare_v6`, an IPv6
/// address written without them.
fn whatwg_host(text: &str, bare_v6: bool) -> Option<Result<urlguard::Host, urlguard::HostError>> {
    if bare_v6 {
        return Some(urlguard::host::parse(&format!("[{text}]"), false));
    }
    let standalone = !text.is_empty() && text.chars().all(|c| c > ' ' && !"/\\?#@:[]".contains(c));
    standalone.then(|| urlguard::host::parse(text, false))
}

pub(crate) fn ip(input: &[u8]) -> Result<Report, String> {
    use core::net::{IpAddr, Ipv4Addr, Ipv6Addr};
    use ipresolve::{AnyInterface, Form, Gai, Hints, Libc, Policy, Reason, Verdict as V};
    let mut report = Report::new("ip", &lossy(input), Verdict::Consistent, "");

    let utf8 = core::str::from_utf8(input).ok();
    let strict = utf8.and_then(ipcanon::canonical);
    report.readings.push(Reading { reader: "Python ipaddress, Go netip (strict)".into(), result: strict.clone().unwrap_or_else(|| "not an IP address".into()) });

    // The address a URL parser hands to the network stack, if it reads one.
    let mut url_reads: Option<IpAddr> = None;
    let mut url_refuses = false;
    if let Some((text, parsed)) = utf8.and_then(|text| Some((text, whatwg_host(text, strict.is_some() && text.contains(':'))?))) {
        url_refuses = parsed.is_err();
        let result = match parsed {
            Ok(urlguard::Host::Ipv4(v4)) => {
                let ip = IpAddr::V4(Ipv4Addr::from(v4));
                url_reads = Some(ip);
                format!("reads {ip}")
            }
            Ok(urlguard::Host::Ipv6(pieces)) => {
                let ip = IpAddr::V6(Ipv6Addr::from(pieces));
                url_reads = Some(ip);
                format!("reads {ip}")
            }
            Ok(urlguard::Host::Domain(name)) => {
                let mut shown = if name.eq_ignore_ascii_case(text) { "a host name".to_string() } else { format!("a host name ({name})") };
                // The 2026 text of the URL Standard only lowercases an ASCII
                // domain; parsers written before it run UTS #46 on xn-- labels.
                if urlguard::idna::to_ascii(&name).is_err() {
                    shown.push_str("; parsers that still validate xn-- labels (Node 22) reject it");
                }
                shown
            }
            Ok(_) => "an empty host".to_string(),
            // UTS #46 added "an xn-- label must not decode to ASCII" late;
            // parsers that predate the rule keep such a label.
            Err(e @ urlguard::HostError::Idna(urlguard::idna::IdnaError::PunycodeToAscii)) => format!("rejects ({e}); older parsers may accept it"),
            Err(e) => format!("rejects ({e})"),
        };
        report.readings.push(Reading { reader: "WHATWG URL parser (browsers, Node)".into(), result });
    }

    let mut gai = Vec::new();
    for (reader, libc) in [("glibc getaddrinfo (connect, curl)", Libc::Glibc), ("musl getaddrinfo (Alpine)", Libc::Musl), ("musl getaddrinfo, 32-bit", Libc::Musl32)] {
        let answer = libc.getaddrinfo(input, Hints::default(), &AnyInterface);
        let result = match answer {
            Gai::Addr(addr) => format!("dials {}", addr.ip),
            Gai::Lookup => "asks DNS for the name".to_string(),
            Gai::Error(e) => format!("fails ({})", crate::words(&e)),
        };
        report.readings.push(Reading { reader: reader.into(), result });
        gai.push(answer);
    }
    let aton = match Libc::Glibc.inet_aton(input) {
        Some(v4) => format!("reads {v4}"),
        None => "rejects".to_string(),
    };
    report.readings.push(Reading { reader: "glibc inet_aton, inet_addr".into(), result: aton });

    let legacy = |report: &mut Report, dials: String| {
        report.push(note("ip/legacy-form", Severity::High, format!("the C library dials {dials}; strict parsers say this is not an IP address")));
    };
    match ipresolve::check(input, &Policy::default()) {
        V::Allow(ip) => {
            // A zone id (`%eth0`) is not URL syntax: the URL parser refuses it.
            let every = if url_refuses { "every reader that accepts it" } else { "every reader" };
            report.summary = format!("A public address: {every} takes it as {ip}.");
            report.canonical = strict;
        }
        V::Resolve => report.summary = "A host name, not an address: every reader asks DNS.".to_string(),
        V::Block(reason) => match reason {
            Reason::NotPublic { ip, dials, info } => {
                if ipresolve::form(input, ip) == Form::Legacy {
                    legacy(&mut report, dials.to_string());
                } else {
                    report.canonical = strict;
                }
                let via = if ip == dials { String::new() } else { format!(" (written as {ip})") };
                report.push(note("ip/not-public", Severity::Low, format!("{dials}{via} is {}, not a public address", crate::words(&info.kind))));
                report.summary = format!("Every reader that accepts it takes it as {dials}, which is not a public address.");
            }
            Reason::LegacyForm(ip) => legacy(&mut report, ip.to_string()),
            Reason::InetAtonPrefix(ip) => report.push(note("ip/inet-aton-prefix", Severity::High, format!("inet_aton reads {ip} from the start and ignores the rest"))),
            // A URL parser either reads an address from such a name (reported
            // below, with the address) or refuses it.
            Reason::NumericName if url_reads.is_some() => {}
            Reason::NumericName => report.push(finding("ip", "NumericName", Some("the C library asks DNS for this name; a WHATWG URL parser rejects it as a malformed IPv4 address".to_string()))),
            Reason::LocalName => {
                report.push(finding("ip", "LocalName", None));
                report.summary = "A conventional name for this machine.".to_string();
            }
            Reason::SingleLabel => {
                report.push(finding("ip", "SingleLabel", None));
                report.summary = "A host name without dots: every reader asks the resolver, which may add a search domain.".to_string();
            }
            Reason::Empty | Reason::InvalidHostname | Reason::NonAscii | Reason::Unresolvable(_) => {
                report.verdict = Verdict::Rejected;
                report.summary = match reason {
                    Reason::NonAscii => "Not ASCII: convert the name first (`proofkit check domain` shows what each IDNA standard makes of it).".to_string(),
                    _ if input.first() == Some(&b'[') => "Brackets are URL syntax: check the address inside them, or the whole URL with `proofkit check url`.".to_string(),
                    other => format!("Not an address or host name ({}).", crate::words(&other)),
                };
            }
            // LibcsDisagree, Nul and whatever the engine learns next.
            other => report.push(finding("ip", &format!("{other:?}"), None)),
        },
    }

    // Two engines, one question: does the URL parser's address reach connect()?
    // When the C libraries already disagree among themselves, that finding
    // stands on its own.
    let same = |a: &Gai, b: &Gai| match (a, b) {
        (Gai::Addr(a), Gai::Addr(b)) => a.ip == b.ip,
        (Gai::Lookup, Gai::Lookup) | (Gai::Error(_), Gai::Error(_)) => true,
        _ => false,
    };
    if let Some(reads) = url_reads {
        let libcs_agree = gai.iter().all(|g| same(g, &gai[0]));
        let dialed = matches!(gai[0], Gai::Addr(a) if a.ip == reads);
        if libcs_agree && !dialed {
            let libc = match gai[0] {
                Gai::Addr(a) => format!("dials {}", a.ip),
                Gai::Lookup => "asks DNS for the name".to_string(),
                Gai::Error(_) => "fails on it".to_string(),
            };
            report.push(note("ip/url-parser-address", Severity::High, format!("a WHATWG URL parser reads {reads}; the C library {libc}")));
        }
    }

    if disagrees(&report) {
        report.verdict = Verdict::Divergent;
        report.summary = "Readers do not take the same address from this host string.".to_string();
    }
    Ok(report)
}

// ---- domain ------------------------------------------------------------------

pub(crate) fn domain(input: &[u8]) -> Result<Report, String> {
    use idnaguard::compare::{compare, Standard, Verdict as V};
    let text = text("domain", input)?;
    let cmp = compare(text);
    let mut report = Report::new("domain", text, Verdict::Consistent, "");
    for outcome in &cmp.outcomes {
        let result = match &outcome.result {
            Ok(ascii) => ascii.clone(),
            Err(why) => format!("rejects ({why})"),
        };
        report.readings.push(Reading { reader: outcome.standard.used_by().to_string(), result });
    }
    // Why each code point is treated differently: context for the verdict.
    for cause in cmp.notes.iter().take(8) {
        let rule = format!("domain/{}", crate::rules::name_of(&format!("{:?}", cause.cause)));
        report.push(note(&rule, Severity::Low, cause.to_string()));
    }
    let accepted: Vec<&str> = cmp.outcomes.iter().filter_map(|o| o.result.as_deref().ok()).collect();
    match cmp.verdict {
        V::Consistent => {
            report.summary = "Every IDNA standard converts this name to the same ASCII domain.".to_string();
            report.canonical = accepted.first().map(|a| a.to_string());
        }
        V::Rejected => {
            report.verdict = Verdict::Rejected;
            report.summary = "No IDNA standard accepts this name.".to_string();
        }
        V::Divergent => {
            let mut distinct: Vec<&str> = accepted.clone();
            distinct.sort_unstable();
            distinct.dedup();
            report.verdict = Verdict::Divergent;
            report.summary = "IDNA standards convert this name to different ASCII domains.".to_string();
            report.push(note("domain/different-ascii", Severity::High, format!("one name, {} hosts: {}", distinct.len(), distinct.join(", "))));
        }
        V::PartlyRejected => {
            // Unmapped IDNA2008 refuses anything that needs mapping, uppercase
            // included; when it is the only one to refuse, that is a note.
            let only_strict = cmp.outcomes.iter().all(|o| o.result.is_ok() || o.standard == Standard::Idna2008Strict);
            if only_strict {
                report.summary = "The standards that map first agree; IDNA2008 without mapping rejects the name.".to_string();
                report.push(finding("domain", "OnlyUnmappedRejects", None));
                report.canonical = accepted.first().map(|a| a.to_string());
            } else {
                report.verdict = Verdict::Divergent;
                report.summary = "Some IDNA standards accept this name and others reject it.".to_string();
                report.push(finding("domain", "PartlyRejected", None));
            }
        }
    }
    Ok(report)
}

// ---- content-type ------------------------------------------------------------

pub(crate) fn content_type(input: &[u8]) -> Result<Report, String> {
    use mimeguard::python::PyOutcome;
    let analysis = mimeguard::guard::analyze(input);
    let mut report = Report::new("content-type", &lossy(input), Verdict::Consistent, "");

    let browser = match &analysis.browser {
        None => "no MIME type (it sniffs the body)".to_string(),
        Some(mime) => {
            let decoder = match (mime.charset(), analysis.browser_encoding) {
                (Some(_), Some(encoding)) => format!("  (decodes as {})", encoding.name()),
                (Some(_), None) => "  (unknown charset label: default decoder)".to_string(),
                _ => String::new(),
            };
            format!("{}{decoder}", latin1(&mime.to_bytes()))
        }
    };
    report.readings.push(Reading { reader: "Browsers (WHATWG MIME Sniffing)".into(), result: browser });
    let charset = |c: Option<&[u8]>| c.map(|c| format!("  charset={}", latin1(c))).unwrap_or_default();
    let go = match analysis.go.err {
        None => format!("{}{}", latin1(&analysis.go.mediatype), charset(analysis.go.charset())),
        Some(e) => format!("rejects ({})", e.message()),
    };
    report.readings.push(Reading { reader: "Go mime.ParseMediaType".into(), result: go });
    let python = match &analysis.python {
        PyOutcome::Modeled { content_type, charset: c } => format!("{}{}", latin1(content_type), charset(c.as_deref())),
        PyOutcome::RaisesValueError { content_type } => format!("{}  (get_content_charset() raises ValueError)", latin1(content_type)),
        _ => "not modelled for this charset".to_string(),
    };
    report.readings.push(Reading { reader: "Python email.message".into(), result: python });

    for f in &analysis.findings {
        let who = match f.parser.name() {
            "go" => "Go",
            "python" => "Python",
            _ => "The browser",
        };
        let what = match f.kind.name() {
            "accepts-what-browser-rejects" => "takes the value as a media type; the browser has none and sniffs the body",
            "rejects-what-browser-accepts" => "rejects a value the browser renders with a type",
            "essence-differs" => "reads a different media type than the browser",
            "charset-hidden" => "does not see the charset the browser decodes with",
            "charset-phantom" => "sees a charset the browser does not use",
            "charset-differs" => "reads a different charset than the browser",
            "browser-list" => "splits the value at commas and keeps the last valid entry; the backends do not",
            "raises" => "raises an exception instead of answering",
            "unmodeled" => "decodes the charset with a codec outside the model",
            other => other,
        };
        let rule = format!("content-type/{}", f.kind.name());
        let (severity, _) = crate::rules::describe(&rule);
        report.push(note(&rule, severity, format!("{who} {what}")));
    }

    if disagrees(&report) {
        report.verdict = Verdict::Divergent;
        report.summary = "The browser and the backend parsers do not read the same type and charset.".to_string();
    } else if analysis.browser.is_none() && analysis.go.err.is_some() {
        report.verdict = Verdict::Rejected;
        report.summary = "Not a media type for the browser or for Go.".to_string();
    } else {
        report.summary = "The browser and the backend parsers read the same type and charset.".to_string();
        report.canonical = mimeguard::guard::strict(input).ok().map(|mime| mime.to_string());
    }
    Ok(report)
}

// ---- data-url ----------------------------------------------------------------

pub(crate) fn data_url(input: &[u8]) -> Result<Report, String> {
    let text = text("data-url", input)?;
    let analysis = dataurlguard::check(text);
    let mut report = Report::new("data-url", text, Verdict::Consistent, "");

    let browser = match &analysis.browser {
        Ok(data) => format!("{}  {}", data.mime_type, show_bytes(&data.body)),
        Err(e) => format!("does not load it ({e})"),
    };
    report.readings.push(Reading { reader: "Browsers (WHATWG Fetch)".into(), result: browser });
    let label = |name: &str| match name {
        "python-urllib" => "Python urllib".to_string(),
        "php-data-wrapper" => "PHP data: wrapper".to_string(),
        "axios" => "axios (Node)".to_string(),
        "node-fetch" => "node-fetch".to_string(),
        "rust-data-url" => "Rust data-url crate".to_string(),
        other => other.to_string(),
    };
    for (backend, decoded) in &analysis.backends {
        let result = match decoded {
            Ok(d) => format!("{}  {}", d.type_.as_deref().unwrap_or("(no type)"), show_bytes(&d.body)),
            Err(why) => format!("rejects ({why})"),
        };
        report.readings.push(Reading { reader: label(backend.name()), result });
    }

    // The engine rates its own findings; proofkit keeps that rating.
    let severity = |s: dataurlguard::guard::Severity| match format!("{s:?}").as_str() {
        "High" => Severity::High,
        "Low" => Severity::Low,
        _ => Severity::Medium,
    };
    for f in &analysis.findings {
        let name = crate::rules::name_of(&format!("{:?}", f.kind));
        let what = match name.as_str() {
            "body" => "decodes different bytes than the browser",
            "type" => "reports a different type than the browser",
            "backend-rejects" => "rejects a URL the browser loads",
            "browser-rejects" => "loads a URL the browser rejects",
            other => other,
        };
        report.push(note(&format!("data-url/{name}"), severity(f.severity), format!("{} {what}", label(f.backend.name()))));
    }
    for quirk in &analysis.chromium_quirks {
        let what = match quirk.name() {
            "tab-or-newline" => "Chromium percent-encodes a tab or newline that the standard removes",
            "hierarchical" => "Chromium reads the type differently when a slash follows data:",
            "charset" => "Chromium rejects this charset parameter or reports another charset",
            _ => "Chromium does not follow the WHATWG processor on this input",
        };
        report.push(note(&format!("data-url/chromium-{}", quirk.name()), severity(quirk.severity()), what.to_string()));
    }

    let nobody = analysis.browser.is_err() && analysis.backends.iter().all(|(_, decoded)| decoded.is_err());
    if nobody {
        report.verdict = Verdict::Rejected;
        report.summary = "Neither browsers nor the backend libraries load this as a data: URL.".to_string();
    } else if disagrees(&report) {
        report.verdict = Verdict::Divergent;
        report.summary = "Browsers and backend libraries do not decode this data: URL to the same type and body.".to_string();
        // The browser's reading, spelled so that everyone reads it that way.
        report.canonical = dataurlguard::canonical(text).ok();
    } else {
        report.summary = "Browsers and backend libraries decode the same type and body.".to_string();
        report.canonical = dataurlguard::canonical(text).ok();
    }
    Ok(report)
}

// ---- cookie ------------------------------------------------------------------

pub(crate) fn cookie(input: &[u8]) -> Result<Report, String> {
    use cookieguard::models::{Model, Output};
    let analysis = cookieguard::desync::analyze(input);
    let mut report = Report::new("cookie", &lossy(input), Verdict::Consistent, "");

    let mut rejecting = 0;
    for model in Model::ALL {
        let result = match analysis.output(model) {
            Some(Output::Err(why)) => {
                rejecting += 1;
                format!("rejects the header ({why})")
            }
            _ => match analysis.view(model) {
                Some(view) if view.is_empty() => "(no cookies)".to_string(),
                Some(view) => view
                    .iter()
                    .map(|(name, value)| match value {
                        Some(value) => format!("{}={}", latin1(name), latin1(value)),
                        None => format!("{} (no value)", latin1(name)),
                    })
                    .collect::<Vec<_>>()
                    .join(" | "),
                None => "rejects the header".to_string(),
            },
        };
        report.readings.push(Reading { reader: model.id().to_string(), result });
    }

    // One finding per (kind, cookie name), naming the stacks it affects.
    let mut grouped: Vec<(String, &'static str, Vec<u8>, Vec<&'static str>)> = Vec::new();
    for difference in &analysis.differences {
        let rule = format!("cookie/{}", crate::rules::name_of(&format!("{:?}", difference.kind)));
        match grouped.iter_mut().find(|(r, _, name, _)| *r == rule && *name == difference.name) {
            Some((_, _, _, stacks)) => stacks.push(difference.model.id()),
            None => grouped.push((rule, difference.kind.describe(), difference.name.clone(), vec![difference.model.id()])),
        }
    }
    for (rule, what, name, stacks) in grouped {
        let (severity, _) = crate::rules::describe(&rule);
        let subject = if name.is_empty() { String::new() } else { format!("{}: ", latin1(&name)) };
        report.push(note(&rule, severity, format!("{subject}{what} ({})", stacks.join(", "))));
    }

    if rejecting == Model::ALL.len() {
        report.verdict = Verdict::Rejected;
        report.summary = "Every server stack rejects this Cookie header.".to_string();
    } else if !analysis.differences.is_empty() || disagrees(&report) {
        report.verdict = Verdict::Divergent;
        report.summary = "Server stacks do not hand the same cookies to the application.".to_string();
    } else {
        report.summary = "Every server stack hands the same cookies to the application.".to_string();
    }
    Ok(report)
}
