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
    Form { name: "json", about: "RFC 8785 JSON Canonicalization Scheme (sorted keys, shortest numbers)", run: json },
    Form { name: "url", about: "WHATWG URL serialization, as a browser's location.href", run: |t| urlguard::Url::parse(t).map(|u| u.href()).map_err(|e| e.to_string()) },
    Form { name: "ip", about: "RFC 5952 text of an IPv6 address; strict dotted-quad IPv4", run: |t| ipcanon::canonical(t).ok_or_else(|| "not an IP address in strict form".to_string()) },
    Form { name: "cidr", about: "address/prefix with the address in canonical text", run: |t| ipcanon::canonical_prefix(t).ok_or_else(|| "not an address/prefix with a network address".to_string()) },
    Form { name: "image", about: "container image reference as distribution resolves it (registry, library/, :latest)", run: |t| imgref::normalize(t).map(|r| r.canonical()).map_err(|e| crate::words(&e)) },
];

/// RFC 8785 of a document the strict parser reads. That parser stops at 128
/// levels and the canonicalizer has no limit of its own, so it is only handed
/// what passed: a document nested a million deep is an error, not a crash.
fn json(text: &str) -> Result<String, String> {
    use crate::scan::{json_reading, JsonReading, JSON_TOO_DEEP};
    match json_reading(text.as_bytes()) {
        JsonReading::Strict => jcs::canonicalize(text).map_err(|_| "not well-formed JSON".to_string()),
        JsonReading::TooDeep(_) => Err(format!("{JSON_TOO_DEEP}, which is as far as proofkit reads")),
        JsonReading::PythonOnly | JsonReading::Invalid(_) => Err("not well-formed JSON".to_string()),
    }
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
        ] {
            assert_eq!(canonicalize(form, input).as_deref(), Ok(want), "{form}");
        }
    }

    #[test]
    fn canonical_forms_are_fixed_points() {
        for (form, input) in [("json", "{\"z\":[3,2,1],\"a\":null}"), ("url", "https://a.example/x y"), ("ip", "::FFFF:1.2.3.4"), ("image", "ghcr.io/o/r:1")] {
            let once = canonicalize(form, input).unwrap();
            assert_eq!(canonicalize(form, &once).as_deref(), Ok(once.as_str()), "{form}");
        }
    }

    #[test]
    fn json_nested_too_deep_is_an_error_and_says_so() {
        let nested = |levels: usize| format!("{}{}", "[".repeat(levels), "]".repeat(levels));
        assert_eq!(canonicalize("json", &nested(128)).as_deref(), Ok(nested(128).as_str()));
        for levels in [130, 1_000, 3_000_000] {
            assert_eq!(canonicalize("json", &nested(levels)).unwrap_err(), "json: nested deeper than 128 levels, which is as far as proofkit reads", "{levels}");
        }
        // Without the closing brackets it is still the depth that stops the reading.
        assert!(canonicalize("json", &"[".repeat(3_000_000)).unwrap_err().contains("nested deeper"));
        assert_eq!(canonicalize("json", "[NaN]").unwrap_err(), "json: not well-formed JSON");
    }

    #[test]
    fn invalid_input_is_an_error() {
        for (form, input) in [("json", "{"), ("url", "no scheme"), ("ip", "0177.0.0.1"), ("cidr", "10.0.0.0/33"), ("image", "a b"), ("yaml", "x")] {
            assert!(canonicalize(form, input).is_err(), "{form} {input:?}");
        }
    }
}
