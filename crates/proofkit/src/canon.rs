//! `canon`: the one spelling of a value that every reader agrees on, so text
//! can be compared, signed, cached or de-duplicated safely.

/// One canonical form.
pub struct Form {
    /// Name on the command line.
    pub name: &'static str,
    /// The rule that defines the canonical spelling.
    pub about: &'static str,
    run: fn(&str) -> Result<String, String>,
}

/// Every canonical form, in the order `proofkit list` prints them.
pub const FORMS: &[Form] = &[
    Form { name: "json", about: "RFC 8785 JSON Canonicalization Scheme (sorted keys, shortest numbers)", run: |t| jcs::canonicalize(t).map_err(|e| e.to_string()) },
    Form { name: "url", about: "WHATWG URL serialization, as a browser's location.href", run: |t| urlguard::Url::parse(t).map(|u| u.href()).map_err(|e| e.to_string()) },
    Form { name: "ip", about: "RFC 5952 text of an IPv6 address; strict dotted-quad IPv4", run: |t| ipcanon::canonical(t).ok_or_else(|| "not an IP address in strict form".to_string()) },
    Form { name: "cidr", about: "address/prefix with the address in canonical text", run: |t| ipcanon::canonical_prefix(t).ok_or_else(|| "not an address/prefix with a network address".to_string()) },
    Form { name: "image", about: "container image reference as distribution resolves it (registry, library/, :latest)", run: |t| imgref::normalize(t).map(|r| r.canonical()).map_err(|e| crate::words(&e)) },
    Form { name: "email", about: "RFC 5321 preferred form, domain in lowercase, of an address twelve mail libraries read as one mailbox", run: email },
];

/// The canonical form that `check email` reports: the RFC 5321 Mailbox in its
/// preferred form (a Dot-string local part where its value is one) with the
/// domain in lowercase, for an address that all twelve libraries accept as the
/// same mailbox. Where they part ways there is no spelling every reader agrees
/// on, and where one of them was left out of the comparison none that is known
/// to be: the reason is the check's own.
fn email(text: &str) -> Result<String, String> {
    use crate::report::{Severity, Verdict};
    use emailguard::rfc5321::{parse_mailbox, Options};
    let report = crate::check::check("email", text.as_bytes())?;
    if let Some(canonical) = report.canonical {
        return Ok(canonical);
    }
    if let Err(error) = parse_mailbox(text, Options::default()) {
        return Err(match parse_mailbox(text, Options { smtputf8: true, ..Options::default() }) {
            Ok(_) => "a Mailbox only with SMTPUTF8 (RFC 6531); canonical forms are given for ASCII addresses".to_string(),
            Err(_) => format!("not a Mailbox of RFC 5321: {error}"),
        });
    }
    // Nothing but a library that was not asked stands between a Mailbox on
    // which the others agree and its canonical form.
    if let (Verdict::Consistent, Some(left_out)) = (report.verdict, report.findings.iter().find(|finding| finding.rule == "email/reader-not-modelled")) {
        return Err(format!("{} ({})", left_out.message, left_out.rule));
    }
    let mut reason = report.summary.trim_end_matches('.').to_string();
    if let Some(first) = reason.get(..1) {
        reason.replace_range(..1, &first.to_lowercase());
    }
    let rules: Vec<&str> = report.findings.iter().filter(|finding| finding.severity > Severity::Low).map(|finding| finding.rule.as_str()).collect();
    if report.verdict != Verdict::Rejected && !rules.is_empty() {
        reason.push_str(&format!(" ({})", rules.join(", ")));
    }
    Err(reason)
}

/// The canonical spelling of `text` as a value of kind `form`.
pub fn canonicalize(form: &str, text: &str) -> Result<String, String> {
    match FORMS.iter().find(|f| f.name == form) {
        Some(f) => (f.run)(text).map_err(|e| format!("{form}: {e}")),
        None => {
            let names: Vec<&str> = FORMS.iter().map(|f| f.name).collect();
            Err(format!("unknown form '{form}' (forms: {})", names.join(", ")))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn known_answers() {
        for (form, input, want) in [
            ("json", "{ \"b\": 1.0, \"a\": [1e2, \"\\u00e9\"] }", "{\"a\":[100,\"é\"],\"b\":1}"),
            ("url", "HTTP://EXAMPLE.com:80/a/../b?x#y", "http://example.com/b?x#y"),
            ("ip", "2001:0DB8:0:0:0:0:0:1", "2001:db8::1"),
            ("cidr", "2001:0DB8::/32", "2001:db8::/32"),
            ("image", "nginx", "docker.io/library/nginx:latest"),
            ("email", "User.Name+tag@Example.COM", "User.Name+tag@example.com"),
        ] {
            assert_eq!(canonicalize(form, input).as_deref(), Ok(want), "{form}");
        }
    }

    #[test]
    fn canonical_forms_are_fixed_points() {
        for (form, input) in [("json", "{\"z\":[3,2,1],\"a\":null}"), ("url", "https://a.example/x y"), ("ip", "::FFFF:1.2.3.4"), ("image", "ghcr.io/o/r:1"), ("email", "o'Reilly@Mail.EXAMPLE.com")] {
            let once = canonicalize(form, input).unwrap();
            assert_eq!(canonicalize(form, &once).as_deref(), Ok(once.as_str()), "{form}");
        }
    }

    #[test]
    fn json_nested_too_deep_is_an_error_and_says_so() {
        let nested = |levels: usize| format!("{}{}", "[".repeat(levels), "]".repeat(levels));
        assert_eq!(canonicalize("json", &nested(128)).as_deref(), Ok(nested(128).as_str()));
        for levels in [129, 130, 1_000, 3_000_000] {
            assert_eq!(canonicalize("json", &nested(levels)).unwrap_err(), "json: nested deeper than 128 levels", "{levels}");
        }
        // Without the closing brackets it is still the depth that stops the reading.
        assert!(canonicalize("json", &"[".repeat(3_000_000)).unwrap_err().contains("nested deeper"));
        assert_eq!(canonicalize("json", "[NaN]").unwrap_err(), "json: not well-formed JSON");
    }

    #[test]
    fn invalid_input_is_an_error() {
        for (form, input) in [("json", "{"), ("url", "no scheme"), ("ip", "0177.0.0.1"), ("cidr", "10.0.0.0/33"), ("image", "a b"), ("email", "a@"), ("yaml", "x")] {
            assert!(canonicalize(form, input).is_err(), "{form} {input:?}");
        }
    }

    #[test]
    fn email_is_check_email_s_canonical_form_or_its_reason() {
        let refused = |input: &str| canonicalize("email", input).unwrap_err();
        // The domain in lowercase, the local part as written: RFC 5321 lets
        // the receiving host tell "User" from "user".
        assert_eq!(canonicalize("email", "x@EXAMPLE.com").as_deref(), Ok("x@example.com"));
        assert_eq!(canonicalize("email", "X@example.com").as_deref(), Ok("X@example.com"));
        // Not a Mailbox of RFC 5321, which is what SMTP carries.
        assert_eq!(refused("alice@example.org)<bob@example.org>"), "email: not a Mailbox of RFC 5321: character not allowed here (at byte 17)");
        assert_eq!(refused(&format!("{}@example.com", "a".repeat(65))), "email: not a Mailbox of RFC 5321: local part longer than 64 octets (at byte 0)");
        assert!(refused(&"a".repeat(2_000)).starts_with("email: not a Mailbox of RFC 5321: "));
        assert_eq!(refused("user@bücher.example"), "email: a Mailbox only with SMTPUTF8 (RFC 6531); canonical forms are given for ASCII addresses");
        // A Mailbox that one of the twelve was not asked about: it makes
        // info@bücher.example of the first and refuses the second.
        for input in ["INFO@xn--bcher-kva.example", "user@xn--a.com"] {
            assert_eq!(refused(input), "email: email-validator was not compared: its model covers ASCII inputs without \"xn--\" (Unicode input goes through NFC and IDNA 2008) (email/reader-not-modelled)");
        }
        // A Mailbox that the libraries do not read alike: no spelling is
        // everyone's, and the check says why.
        assert_eq!(refused("INFO@example.com"), "email: libraries read different mailboxes of the same domain in this address (email/local-split)");
        assert_eq!(refused("\"john.doe\"@example.com"), "email: some libraries accept this address and others reject it (email/acceptance-diverges)");
        assert_eq!(refused("a%b@example.com"), "email: the libraries compared here agree; mail software is known to route, rewrite or show this address in its own way (email/percent-hack)");
    }
}
