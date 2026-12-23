//! Relative URL resolution: what a link, a redirect's `Location` or a
//! `urljoin` call resolves to, as each of four readers computes it.
//!
//! - `url_resolve`: for each reference against one base, the result of the
//!   WHATWG URL Standard (browsers, `new URL(ref, base)`), RFC 3986 §5.2
//!   (strict), CPython's `urllib.parse.urljoin` and Go's `net/url`
//!   `ResolveReference`; where they disagree, which components differ and the
//!   known mechanisms behind it.
//!
//! Engines: `urlguard` (WHATWG, every WPT URL test), `uriref::resolve`
//! (RFC 3986 §5.4 table), `uriref::python` and `uriref::go` (byte-identical to
//! CPython 3.13.18 and go1.24.13 on 10,480 recorded pairs and on fresh random
//! ones in `make verify-full`).

use crate::val::{arr, b, get_str, get_strings, n, null, obj, opt_s, s};
use mcpserve::{Json, Tool, ToolResult};
use uriref::go::GoErrorKind;
use uriref::python::JoinStep;

/// The tools of this group, in the order clients list them.
pub fn tools() -> Vec<Tool> {
    vec![url_resolve()]
}

/// Most references in one call.
pub const MAX_REFERENCES: usize = 500;
/// Longest base or reference, in characters.
pub const MAX_URL_CHARS: usize = 8192;
/// Most references named in the summary sentence.
const MAX_NAMED: usize = 5;
/// Longest URL quoted in a sentence.
const MAX_QUOTE: usize = 120;

/// One way of resolving a reference against a base.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Reader {
    /// WHATWG URL Standard (urlguard).
    Whatwg,
    /// RFC 3986 §5.2, strict (uriref::resolve).
    Rfc3986,
    /// CPython 3.13 `urllib.parse.urljoin` (uriref::python).
    Python,
    /// Go 1.24 `net/url` `ResolveReference` (uriref::go).
    Go,
}

impl Reader {
    /// Every reader, in the order results list them.
    pub const ALL: [Reader; 4] = [Reader::Whatwg, Reader::Rfc3986, Reader::Python, Reader::Go];

    /// The name used in arguments and results.
    pub fn name(self) -> &'static str {
        match self {
            Reader::Whatwg => "whatwg",
            Reader::Rfc3986 => "rfc3986",
            Reader::Python => "python",
            Reader::Go => "go",
        }
    }

    /// A reader by name.
    pub fn from_name(name: &str) -> Option<Reader> {
        Reader::ALL.into_iter().find(|r| r.name() == name)
    }

    /// What the reader stands for.
    pub fn covers(self) -> &'static str {
        match self {
            Reader::Whatwg => "WHATWG URL Standard: how browsers resolve links, redirects and fetch() URLs, and new URL(ref, base) in Node.js, Deno and Bun (shipping engines can lag the standard in rare corners)",
            Reader::Rfc3986 => "RFC 3986 section 5.2, strict: the specification's own algorithm, purely syntactic (no percent-decoding, case folding or host checks)",
            Reader::Python => "CPython 3.13 urllib.parse.urljoin(base, ref), which requests uses for redirects and Scrapy for response.urljoin",
            Reader::Go => "Go 1.24 net/url: url.Parse of both, then base.ResolveReference(ref).String(), which net/http uses to follow redirects",
        }
    }

    /// The name used in sentences.
    fn label(self) -> &'static str {
        match self {
            Reader::Whatwg => "WHATWG",
            Reader::Rfc3986 => "RFC 3986",
            Reader::Python => "Python's urljoin",
            Reader::Go => "Go",
        }
    }
}

const READER_NAMES: &str = r#"["whatwg","rfc3986","python","go"]"#;

fn url_resolve() -> Tool {
    let input = format!(
        r#"{{"type":"object","properties":{{
"base":{{"type":"string","minLength":1,"maxLength":{MAX_URL_CHARS},"description":"The URL the references are relative to: the page's URL for links in it, the request URL for an HTTP redirect's Location, the first argument of urljoin or ResolveReference."}},
"references":{{"type":"array","items":{{"type":"string","maxLength":{MAX_URL_CHARS}}},"minItems":1,"maxItems":{MAX_REFERENCES},"description":"References as written: href or src values, Location headers, paths such as ../img/a.png or //cdn.example.com/x.js. An empty string means the current document."}},
"readers":{{"type":"array","items":{{"type":"string","enum":{READER_NAMES}}},"minItems":1,"description":"Readers to ask. whatwg = browsers and new URL() in Node.js, Deno and Bun; rfc3986 = RFC 3986 section 5.2, strict; python = CPython 3.13 urllib.parse.urljoin; go = Go 1.24 url.Parse + ResolveReference. Default: all four."}}
}},"required":["base","references"],"additionalProperties":false}}"#
    );
    let output = r#"{"type":"object","properties":{
"base":{"type":"string"},
"readers":{"type":"array","description":"The readers asked, and what each stands for.","items":{"type":"object","properties":{"name":{"type":"string"},"covers":{"type":"string"}},"required":["name","covers"],"additionalProperties":false}},
"base_errors":{"type":"array","description":"Readers that cannot use the base at all; every reference fails in them.","items":{"type":"object","properties":{"reader":{"type":"string"},"error":{"type":"string"}},"required":["reader","error"],"additionalProperties":false}},
"counts":{"type":"object","properties":{"same":{"type":"integer"},"readers_disagree":{"type":"integer"},"error":{"type":"integer"}},"required":["same","readers_disagree","error"],"additionalProperties":false},
"results":{"type":"array","description":"One entry per reference, in the order given.","items":{"type":"object","properties":{
"reference":{"type":"string"},
"verdict":{"type":"string","enum":["same","readers_disagree","error"],"description":"same: every reader gives the same URL; readers_disagree: they give different URLs, or some fail and others do not; error: every reader fails."},
"agree":{"type":"boolean"},
"explanation":{"type":"string"},
"answers":{"type":"array","items":{"type":"object","properties":{
"reader":{"type":"string"},
"result":{"type":["string","null"],"description":"The resolved URL, null when the reader fails."},
"error":{"type":["string","null"]}
},"required":["reader","result","error"],"additionalProperties":false}},
"differences":{"type":"array","description":"The components (RFC 3986 Appendix B split of each result) on which the readers that succeeded disagree.","items":{"type":"object","properties":{
"component":{"type":"string","enum":["scheme","authority","path","query","fragment"]},
"values":{"type":"array","items":{"type":"object","properties":{"readers":{"type":"array","items":{"type":"string"}},"value":{"type":["string","null"],"description":"null: the component is absent (no ? for a query, no # for a fragment)."}},"required":["readers","value"],"additionalProperties":false}},
"same_after":{"type":["string","null"],"enum":["percent_decoding","case_folding","default_port",null],"description":"The values are equal once percent-escapes are decoded, letters are lower-cased, or an empty port or the scheme's default port is dropped; null when they differ in substance."}
},"required":["component","values","same_after"],"additionalProperties":false}},
"causes":{"type":"array","description":"Known mechanisms behind the disagreement, each stated for this input.","items":{"type":"object","properties":{"id":{"type":"string"},"message":{"type":"string"}},"required":["id","message"],"additionalProperties":false}}
},"required":["reference","verdict","agree","explanation","answers","differences","causes"],"additionalProperties":false}}
},"required":["base","readers","base_errors","counts","results"],"additionalProperties":false}"#;
    Tool::new(
        "url_resolve",
        "What a relative URL resolves to in browsers, RFC 3986, Python and Go",
        "Resolves relative references (href and src values, redirect Location headers, paths such as ../a or //cdn.example.com/x) against a base URL the way browsers and new URL() (WHATWG URL Standard), RFC 3986 section 5.2, Python's urllib.parse.urljoin and Go's net/url ResolveReference each do it, and says where and why they disagree. Call it when writing or reviewing code that joins URLs, follows redirects, rewrites links or crawls, or when a link resolves somewhere unexpected, instead of reasoning it out: urljoin returns the reference unchanged for a base like s3:// or git+https://, reads http:g as relative and drops empty path segments, an empty reference keeps the base's fragment in Go and Python, browsers read \\ as /, strip spaces and treat %2e as a dot, and Go re-encodes the path and rejects a bad % escape. Pure computation: nothing is fetched.",
        &input,
        url_handler,
    )
    .output_schema(output)
    .read_only()
    .idempotent()
}

// ---------------------------------------------------------------------------
// the four readings
// ---------------------------------------------------------------------------

/// One reader's answer for one reference.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Reading {
    /// Which reader.
    pub reader: Reader,
    /// The resolved URL.
    pub result: Result<String, String>,
    /// Python only: the branch of urljoin that answered.
    pub python_step: Option<JoinStep>,
    /// Go only: the kind of url.Parse error, if any.
    pub go_error: Option<(bool, GoErrorKind)>,
}

/// Why the base alone cannot be used, per reader.
fn base_error(reader: Reader, base: &str) -> Option<String> {
    match reader {
        Reader::Whatwg => urlguard::Url::parse(base).err().map(|e| format!("the base is not a valid URL: {e}")),
        Reader::Rfc3986 => uriref::resolve(base, "")
            .is_none()
            .then(|| "the base has no scheme, so it is not an absolute URI (RFC 3986 section 5.1 needs one)".to_string()),
        Reader::Python => uriref::python::urlparse(base, "")
            .err()
            .map(|kind| uriref::python::PyError { in_base: true, kind }.to_string()),
        Reader::Go => uriref::go::parse(base)
            .err()
            .map(|kind| uriref::go::GoError { in_base: true, kind }.to_string()),
    }
}

fn whatwg_error(e: urlguard::ParseError, base: &str) -> String {
    match e {
        urlguard::ParseError::InvalidBase => match urlguard::Url::parse(base) {
            Err(inner) => format!("the base is not a valid URL: {inner}"),
            Ok(_) => "the base is not a valid URL".into(),
        },
        urlguard::ParseError::MissingScheme => {
            let scheme = urlguard::Url::parse(base).map(|u| u.scheme().to_string()).unwrap_or_default();
            format!("the base {scheme}: URL has an opaque path (no / after the scheme), so only a #fragment can be resolved against it")
        }
        urlguard::ParseError::HostMissing => {
            "the result would have no host, which http, https, ws, wss and ftp URLs require".into()
        }
        other => other.to_string(),
    }
}

/// Resolve `reference` against `base` in `reader`.
pub fn read(reader: Reader, base: &str, reference: &str) -> Reading {
    let mut reading = Reading { reader, result: Err(String::new()), python_step: None, go_error: None };
    reading.result = match reader {
        Reader::Whatwg => match urlguard::Url::parse_with_base(reference, base) {
            Ok(u) => Ok(u.href()),
            Err(e) => Err(whatwg_error(e, base)),
        },
        Reader::Rfc3986 => uriref::resolve(base, reference).ok_or_else(|| {
            "the base has no scheme, so it is not an absolute URI (RFC 3986 section 5.1 needs one)".to_string()
        }),
        Reader::Python => match uriref::python::urljoin_step(base, reference) {
            Ok((url, step)) => {
                reading.python_step = Some(step);
                Ok(url)
            }
            Err(e) => Err(e.to_string()),
        },
        Reader::Go => match uriref::go::resolve_reference(base, reference) {
            Ok(url) => Ok(url),
            Err(e) => {
                reading.go_error = Some((e.in_base, e.kind));
                let mut text = e.to_string();
                if e.kind == GoErrorKind::ColonInFirstSegment {
                    text.push_str(" (write a relative path whose first segment has a colon as ./x:y)");
                }
                Err(text)
            }
        },
    };
    reading
}

// ---------------------------------------------------------------------------
// differences by component
// ---------------------------------------------------------------------------

const COMPONENTS: [&str; 5] = ["scheme", "authority", "path", "query", "fragment"];

/// The characters a reader kept as written and the ones it percent-encoded.
type KeptEncoded = (Vec<String>, Vec<String>);

fn component(url: &str, which: usize) -> Option<&str> {
    let p = uriref::parse(url);
    match which {
        0 => p.scheme,
        1 => p.authority,
        2 => Some(p.path),
        3 => p.query,
        _ => p.fragment,
    }
}

/// Bytes after decoding every valid `%XX`.
fn pct_decode(text: &str) -> Vec<u8> {
    let b = text.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' && i + 2 < b.len() && b[i + 1].is_ascii_hexdigit() && b[i + 2].is_ascii_hexdigit() {
            let h = |c: u8| (c as char).to_digit(16).unwrap_or(0) as u8;
            out.push(h(b[i + 1]) << 4 | h(b[i + 2]));
            i += 3;
        } else {
            out.push(b[i]);
            i += 1;
        }
    }
    out
}

/// `authority` without an empty port or the default port of `scheme`,
/// lower-cased.
fn without_default_port(authority: &str, scheme: &str) -> String {
    let lower = authority.to_ascii_lowercase();
    let port = match scheme.to_ascii_lowercase().as_str() {
        "http" | "ws" => ":80",
        "https" | "wss" => ":443",
        "ftp" => ":21",
        _ => "",
    };
    if let Some(rest) = lower.strip_suffix(':') {
        return rest.to_string();
    }
    match lower.strip_suffix(port).filter(|_| !port.is_empty()) {
        Some(rest) if !rest.ends_with(':') => rest.to_string(),
        _ => lower,
    }
}

/// How differing values of one component are still the same, if they are.
fn same_after(which: usize, values: &[Option<&str>], scheme: &str) -> Option<&'static str> {
    let present: Vec<&str> = values.iter().flatten().copied().collect();
    if present.len() != values.len() {
        return None;
    }
    let all_eq = |f: &dyn Fn(&str) -> Vec<u8>| present.windows(2).all(|w| f(w[0]) == f(w[1]));
    if all_eq(&|v| pct_decode(v)) {
        return Some("percent_decoding");
    }
    if (which == 0 || which == 1) && all_eq(&|v| v.to_ascii_lowercase().into_bytes()) {
        return Some("case_folding");
    }
    if which == 1 && all_eq(&|v| without_default_port(v, scheme).into_bytes()) {
        return Some("default_port");
    }
    None
}

/// Whether every component on which the readers that succeeded disagree is
/// the same after percent-decoding, case folding or dropping a default port.
pub fn all_differences_equivalent(readings: &[Reading]) -> bool {
    let d = differences(readings);
    !d.is_empty()
        && d.iter().all(|x| match x {
            Json::Object(pairs) => pairs.iter().any(|(k, v)| k == "same_after" && !matches!(v, Json::Null)),
            _ => false,
        })
}

fn differences(readings: &[Reading]) -> Vec<Json> {
    let ok: Vec<(&Reading, &str)> =
        readings.iter().filter_map(|r| r.result.as_deref().ok().map(|u| (r, u))).collect();
    if ok.len() < 2 {
        return Vec::new();
    }
    let scheme = component(ok[0].1, 0).unwrap_or("").to_string();
    let mut out = Vec::new();
    for (which, name) in COMPONENTS.iter().enumerate() {
        let mut groups: Vec<(Option<&str>, Vec<&'static str>)> = Vec::new();
        for (r, url) in &ok {
            let v = component(url, which);
            match groups.iter_mut().find(|(gv, _)| *gv == v) {
                Some(g) => g.1.push(r.reader.name()),
                None => groups.push((v, vec![r.reader.name()])),
            }
        }
        if groups.len() < 2 {
            continue;
        }
        let values: Vec<Option<&str>> = groups.iter().map(|(v, _)| *v).collect();
        let note = same_after(which, &values, &scheme);
        out.push(obj(vec![
            ("component", s(*name)),
            (
                "values",
                arr(groups
                    .into_iter()
                    .map(|(v, names)| {
                        obj(vec![("readers", arr(names.into_iter().map(s).collect())), ("value", opt_s(v))])
                    })
                    .collect()),
            ),
            ("same_after", opt_s(note)),
        ]));
    }
    out
}

// ---------------------------------------------------------------------------
// causes
// ---------------------------------------------------------------------------

/// The part of a reference before its query and fragment.
fn before_query(reference: &str) -> &str {
    let end = reference.find(['?', '#']).unwrap_or(reference.len());
    &reference[..end]
}

fn is_c0_or_space(c: char) -> bool {
    c <= ' '
}

/// The reference as WHATWG reads it: leading and trailing C0 controls and
/// spaces stripped, tabs and line breaks removed.
pub fn whatwg_trimmed(reference: &str) -> String {
    reference.trim_matches(is_c0_or_space).chars().filter(|&c| !matches!(c, '\t' | '\n' | '\r')).collect()
}

/// Whether `text` starts with two of `/` and `\\` (WHATWG's `//` in special URLs).
fn two_slashes(text: &str) -> bool {
    let b = text.as_bytes();
    b.len() >= 2 && matches!(b[0], b'/' | b'\\') && matches!(b[1], b'/' | b'\\')
}

/// The scheme of `text` if it starts with one (RFC 3986 grammar).
fn scheme_of(text: &str) -> Option<&str> {
    uriref::parse(text).scheme
}

/// WHATWG's scheme of the base, if it parses.
fn whatwg_base_scheme(base: &str) -> Option<String> {
    urlguard::Url::parse(base).ok().map(|u| u.scheme().to_string())
}

/// `%2e`-spelled dot segments in the path of a reference (`.%2e`, `%2E`);
/// none for an opaque path (`mailto:./%2e`), which has no segments.
pub fn encoded_dot_segments(reference: &str) -> Vec<String> {
    let p = uriref::parse(reference);
    if p.scheme.is_some() && p.authority.is_none() && !p.path.starts_with('/') {
        return Vec::new();
    }
    let path = before_query(p.path);
    let mut out: Vec<String> = Vec::new();
    for seg in path.split(['/', '\\']) {
        let lower = seg.to_ascii_lowercase();
        if lower.contains("%2e") && matches!(lower.as_str(), "%2e" | ".%2e" | "%2e." | "%2e%2e") && !out.contains(&seg.to_string())
        {
            out.push(seg.to_string());
        }
    }
    out
}

/// Characters a URI cannot contain as written (RFC 3986 section 2): space,
/// controls other than tab and line breaks, non-ASCII, and `"<>\^`{|}`.
fn not_uri_chars(reference: &str) -> Vec<char> {
    let mut out = Vec::new();
    for c in reference.chars() {
        let bad = c == ' '
            || (c < ' ' && !matches!(c, '\t' | '\n' | '\r'))
            || c == '\u{7f}'
            || !c.is_ascii()
            || matches!(c, '"' | '<' | '>' | '\\' | '^' | '`' | '{' | '|' | '}');
        if bad && !out.contains(&c) {
            out.push(c);
        }
    }
    out
}

/// `%XX` of every UTF-8 byte of `c`, upper-case hex.
fn pct_of(c: char) -> String {
    let mut buf = [0u8; 4];
    c.encode_utf8(&mut buf).bytes().map(|b| format!("%{b:02X}")).collect()
}

fn shown_char(c: char) -> String {
    match c {
        ' ' => "space".into(),
        c if (c as u32) < 0x20 || c == '\u{7f}' => format!("U+{:04X}", c as u32),
        '`' => "backtick".into(),
        c => format!("`{c}`"),
    }
}

fn join_names(names: &[&str]) -> String {
    match names {
        [] => String::new(),
        [one] => (*one).to_string(),
        [a, b] => format!("{a} and {b}"),
        _ => format!("{} and {}", names[..names.len() - 1].join(", "), names[names.len() - 1]),
    }
}

/// `text` with control characters made visible (`\t`, `\n`, `\r`,
/// `\u{..}`); everything else as it is.
fn visible(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '\t' => out.push_str("\\t"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            c if c.is_control() || matches!(c, '\u{2028}' | '\u{2029}') => out.push_str(&format!("\\u{{{:x}}}", c as u32)),
            c => out.push(c),
        }
    }
    out
}

fn quote(text: &str) -> String {
    let shown: String = text.chars().take(MAX_QUOTE).collect();
    let shown = visible(&shown);
    if text.chars().count() > MAX_QUOTE { format!("`{shown}…`") } else { format!("`{shown}`") }
}

fn cause(id: &str, message: String) -> (String, String) {
    (id.to_string(), message)
}

/// Known mechanisms behind a disagreement, each stated for this input.
pub fn causes(base: &str, reference: &str, readings: &[Reading]) -> Vec<(String, String)> {
    let mut out = Vec::new();
    let get = |r: Reader| readings.iter().find(|x| x.reader == r);
    let has = |r: Reader| get(r).is_some();
    let special_base = whatwg_base_scheme(base).is_some_and(|sc| urlguard::is_special_scheme(&sc));
    let trimmed = whatwg_trimmed(reference);

    // Python: a base scheme urljoin does not resolve against.
    if let Some(Reading { python_step: Some(JoinStep::Unchanged { base_scheme_relative: false }), .. }) = get(Reader::Python) {
        let sc = uriref::python::urlparse(base, "").map(|p| p.scheme).unwrap_or_default();
        out.push(cause(
            "python-scheme-not-relative",
            format!(
                "Python's urljoin resolves only against the schemes in urllib.parse.uses_relative (http, https, ftp, file, ws, wss, sftp, svn and a few more); the base's scheme {} is not one of them, so urljoin returns the reference unchanged.",
                if sc.is_empty() { "(none)".to_string() } else { format!("`{sc}:`") }
            ),
        ));
    }

    // http:g against an http: base.
    if let (Some(rs), Some(bs)) = (scheme_of(reference), scheme_of(base)) {
        let rest = &reference[rs.len() + 1..];
        let rfc_without_host = get(Reader::Rfc3986).is_none_or(|r| r.result.as_deref().map_or(true, |u| uriref::parse(u).authority.is_none()));
        if rs.eq_ignore_ascii_case(bs) && !rest.starts_with("//") && !(special_base && two_slashes(rest)) && rfc_without_host {
            out.push(cause(
                "same-scheme-without-slashes",
                format!(
                    "{} repeats the base's scheme without `//`: RFC 3986 (strict) and Go keep it as a URI of its own, while WHATWG (for http, https, ws, wss, ftp and file) and Python's urljoin (for the schemes in uses_relative) drop the scheme and resolve the rest, {}, as a relative reference.",
                    quote(reference),
                    quote(rest)
                ),
            ));
        }
    }

    // https:g against an http: base: WHATWG reads a host after a special scheme.
    if let Some(rs) = scheme_of(reference) {
        let rest = &trimmed[rs.len() + 1..];
        let lower = rs.to_ascii_lowercase();
        let base_scheme = whatwg_base_scheme(base).unwrap_or_default();
        let rfc_without_host = get(Reader::Rfc3986).is_none_or(|r| r.result.as_deref().map_or(true, |u| uriref::parse(u).authority.is_none()));
        if has(Reader::Whatwg)
            && urlguard::is_special_scheme(&lower)
            && lower != base_scheme
            && !two_slashes(rest)
            && rfc_without_host
        {
            let how = if lower == "file" {
                format!("reads it as the file path `file:///{}`", before_query(rest))
            } else {
                "reads what follows the colon as the host".to_string()
            };
            out.push(cause(
                "special-scheme-without-slashes",
                format!(
                    "{} names `{lower}:`, a scheme WHATWG treats specially, without `//`: WHATWG {how}, while RFC 3986, Python and Go keep it as a URI without a host.",
                    quote(reference),
                ),
            ));
        }
    }

    // An empty reference.
    if reference.is_empty() {
        out.push(cause(
            "empty-reference",
            "An empty reference means the current document: WHATWG and RFC 3986 give the base without its fragment, Go's ResolveReference keeps the base's fragment, and Python's urljoin returns the base exactly as given.".into(),
        ));
    }

    // Leading/trailing whitespace and controls, tabs, line breaks.
    let edge = reference.starts_with(is_c0_or_space) || reference.ends_with(is_c0_or_space);
    let breaks = reference.contains(['\t', '\n', '\r']);
    if edge || breaks {
        let what = match (edge, breaks) {
            (true, true) => "leading or trailing whitespace or control characters, tabs or line breaks among them",
            (true, false) => "leading or trailing spaces or control characters",
            _ => "tabs or line breaks",
        };
        let mut parts = Vec::new();
        if has(Reader::Whatwg) {
            parts.push("WHATWG strips leading and trailing spaces and control characters and removes every tab and line break".to_string());
        }
        match get(Reader::Python).map(|r| r.python_step) {
            Some(Some(JoinStep::Unchanged { .. })) => {
                parts.push("Python's urljoin returns the reference unchanged here, whitespace and all".into())
            }
            Some(Some(_)) => parts.push("Python's urljoin strips only the leading ones and removes tabs and line breaks".into()),
            _ => {}
        }
        if let Some(Reading { go_error: Some((false, GoErrorKind::ControlCharacter)), .. }) = get(Reader::Go) {
            parts.push("Go rejects control characters".into());
        }
        if has(Reader::Rfc3986) {
            parts.push("RFC 3986 takes the reference as written".into());
        }
        out.push(cause("whitespace", format!("{} has {what}: {}.", quote(reference), parts.join("; "))));
    }

    // Backslashes in a special URL.
    if has(Reader::Whatwg) && special_base && before_query(&trimmed).contains('\\') && scheme_of(&trimmed).is_none_or(urlguard::is_special_scheme) {
        out.push(cause(
            "backslash",
            "WHATWG reads `\\` as `/` in http, https, ws, wss, ftp and file URLs, as browsers do for links and redirects; RFC 3986 and Python's urljoin keep `\\` as an ordinary character, and Go writes it as %5C.".into(),
        ));
    }

    // %2e dot segments.
    if has(Reader::Whatwg) {
        let segs = encoded_dot_segments(&trimmed);
        if !segs.is_empty() {
            let list: Vec<String> = segs.iter().map(|x| format!("`{x}`")).collect();
            out.push(cause(
                "encoded-dot-segment",
                format!(
                    "WHATWG treats `%2e` as `.` in a path, so {} counts as a dot segment and is resolved; RFC 3986, Python and Go treat it as an ordinary segment name.",
                    list.join(", ")
                ),
            ));
        }
    }

    // Python: dots kept in a network-path reference; empty segments dropped.
    match get(Reader::Python).and_then(|r| r.python_step) {
        Some(JoinStep::NetworkPath) => {
            let path = uriref::python::urlparse(reference, "").map(|p| p.path).unwrap_or_default();
            if path.split('/').any(|seg| seg == "." || seg == "..") {
                out.push(cause(
                    "python-network-path-dots",
                    "Python's urljoin returns a reference that has its own host (`//host/...`) without removing the `.` and `..` segments from its path; the other readers remove them.".into(),
                ));
            }
        }
        Some(JoinStep::Merged { dropped_empty: true, .. }) => out.push(cause(
            "python-empty-segments",
            "Python's urljoin drops empty segments when it merges a relative path with the base's directory (`a//b` becomes `a/b`), so the `//` disappears and a `..` after it climbs one level higher; the other readers keep the empty segment.".into(),
        )),
        _ => {}
    }

    // `//` with an empty host.
    if let Some(after) = reference.strip_prefix("//") {
        if (after.is_empty() || after.starts_with(['/', '?', '#'])) && uriref::parse(base).authority.is_some_and(|a| !a.is_empty()) {
            out.push(cause(
                "empty-authority",
                format!(
                    "{} starts with `//` and an empty host: RFC 3986 keeps the empty host; WHATWG skips extra slashes in http, https, ws, wss and ftp URLs and takes the next segment as the host (and fails when there is none); Python's urljoin and Go keep the base's host instead.",
                    quote(reference)
                ),
            ));
        }
    }

    // Opaque base.
    if has(Reader::Whatwg)
        && urlguard::Url::parse(base).is_ok_and(|u| u.has_opaque_path())
        && !trimmed.starts_with('#')
        && scheme_of(&trimmed).is_none()
    {
        out.push(cause(
            "opaque-base",
            "The base has an opaque path (like mailto:, urn:, data: or javascript: URLs, no `/` after the scheme): WHATWG can only attach a #fragment to it and fails for anything else, while RFC 3986 and Go merge the reference with it anyway.".into(),
        ));
    }

    // Go: a bad % escape.
    if let Some(Reading { go_error: Some((false, GoErrorKind::Escape)), .. }) = get(Reader::Go) {
        out.push(cause(
            "go-invalid-escape",
            "Go's url.Parse rejects a `%` that is not followed by two hex digits (and, in a host, any escape of an ASCII byte other than %25); the other readers keep the `%` as written.".into(),
        ));
    }

    // Characters a URI cannot contain: who encodes, who keeps.
    let chars: Vec<char> = not_uri_chars(reference).into_iter().filter(|c| !matches!(c, '\\') || !special_base).collect();
    if !chars.is_empty() {
        // (kept, encoded) per group of readers.
        let mut groups: Vec<(KeptEncoded, Vec<&str>)> = Vec::new();
        for r in readings {
            let Ok(url) = &r.result else { continue };
            let (mut kept, mut encoded) = (Vec::new(), Vec::new());
            for &c in &chars {
                if url.contains(c) {
                    kept.push(shown_char(c));
                } else if url.contains(&pct_of(c)) {
                    encoded.push(shown_char(c));
                }
            }
            if kept.is_empty() && encoded.is_empty() {
                continue;
            }
            let key = (kept, encoded);
            match groups.iter_mut().find(|(k, _)| *k == key) {
                Some(g) => g.1.push(r.reader.label()),
                None => groups.push((key, vec![r.reader.label()])),
            }
        }
        if groups.len() > 1 {
            let list: Vec<String> = chars.iter().take(8).map(|&c| shown_char(c)).collect();
            let parts: Vec<String> = groups
                .iter()
                .map(|((kept, encoded), names)| {
                    let one = names.len() == 1;
                    let (enc, keep) = if one { ("percent-encodes", "keeps") } else { ("percent-encode", "keep") };
                    let what = match (kept.is_empty(), encoded.is_empty()) {
                        (false, true) => format!("{keep} them as written"),
                        (true, false) => format!("{enc} them"),
                        _ => format!("{enc} {} and {keep} {}", encoded.join(", "), kept.join(", ")),
                    };
                    format!("{} {what}", join_names(names))
                })
                .collect();
            out.push(cause(
                "not-uri-characters",
                format!("The reference has characters a URI cannot contain as written ({}): {}.", list.join(", "), parts.join("; ")),
            ));
        }
    }

    // `?` or `#` with nothing after it.
    let (pre_frag, frag) = match trimmed.find('#') {
        Some(i) => (&trimmed[..i], Some(&trimmed[i + 1..])),
        None => (trimmed.as_str(), None),
    };
    let empty_query = pre_frag.ends_with('?') && pre_frag.matches('?').count() == 1;
    let empty_fragment = frag == Some("");
    if empty_query || empty_fragment {
        let what = match (empty_query, empty_fragment) {
            (true, true) => "an empty query (`?`) and an empty fragment (`#`)",
            (true, false) => "an empty query (`?` with nothing after it)",
            _ => "an empty fragment (`#` with nothing after it)",
        };
        out.push(cause(
            "empty-query-or-fragment",
            format!(
                "{} has {what}: WHATWG and RFC 3986 keep it; Python's urljoin cannot tell an empty query or fragment from none, so it drops it (and a reference with no path keeps the base's query); Go keeps an empty query but drops an empty fragment, and a reference with neither path nor query then keeps the base's fragment.",
                quote(reference)
            ),
        ));
    }
    let base_pre_frag = base.split('#').next().unwrap_or("");
    if base_pre_frag.ends_with('?') && base_pre_frag.matches('?').count() == 1 && pre_frag.is_empty() && !reference.is_empty() {
        out.push(cause(
            "base-empty-query",
            "The base ends in an empty query (`?`): WHATWG and RFC 3986 keep it when the reference inherits the base's query, while Python's urljoin and Go drop it.".into(),
        ));
    }
    // An empty host written or left out.
    let (mut empty_host, mut no_host) = (Vec::new(), Vec::new());
    for r in readings {
        if let Ok(u) = &r.result {
            match uriref::parse(u).authority {
                Some("") => empty_host.push(r.reader.label()),
                None => no_host.push(r.reader.label()),
                _ => {}
            }
        }
    }
    if !empty_host.is_empty() && !no_host.is_empty() {
        out.push(cause(
            "empty-host-written",
            format!(
                "{} {} `//` with an empty host after the scheme, while {} {} no host at all.",
                join_names(&empty_host),
                if empty_host.len() == 1 { "writes" } else { "write" },
                join_names(&no_host),
                if no_host.len() == 1 { "writes" } else { "write" }
            ),
        ));
    }
    if frag.is_some_and(|f| f.contains('#')) && has(Reader::Go) {
        out.push(cause(
            "hash-in-fragment",
            "The fragment itself contains `#`: Go writes it as %23, while WHATWG, RFC 3986 and Python keep it as written.".into(),
        ));
    }

    // WHATWG serializes a special URL with a path of at least `/`.
    if let Some(Ok(w)) = get(Reader::Whatwg).map(|r| r.result.as_deref()) {
        let wp = uriref::parse(w);
        if wp.path == "/"
            && wp.scheme.is_some_and(urlguard::is_special_scheme)
            && readings.iter().any(|r| r.result.as_deref().is_ok_and(|u| uriref::parse(u).path.is_empty()))
        {
            out.push(cause(
                "whatwg-root-path",
                "WHATWG always writes an http, https, ws, wss, ftp or file URL with a path of at least `/` (`http://g` becomes `http://g/`); RFC 3986, Python and Go leave the path empty.".into(),
            ));
        }
    }

    // A special base written without `//`.
    if let (Some(bs), Some(ws)) = (scheme_of(base), whatwg_base_scheme(base)) {
        let rest = base.trim_start_matches(is_c0_or_space)[bs.len() + 1..].to_string();
        if urlguard::is_special_scheme(&ws) && ws != "file" && !two_slashes(&rest) {
            out.push(cause(
                "special-base-without-slashes",
                format!(
                    "The base names `{ws}:` without `//`: WHATWG reads what follows the colon as the host (it parses the base as {}), while RFC 3986, Python and Go keep the base without a host.",
                    urlguard::Url::parse(base).map(|u| quote(&u.href())).unwrap_or_default()
                ),
            ));
        }
    }

    // A non-ASCII host.
    let authorities: Vec<&str> =
        readings.iter().filter_map(|r| r.result.as_deref().ok()).filter_map(|u| uriref::parse(u).authority).collect();
    if authorities.iter().any(|a| !a.is_ascii()) && authorities.iter().any(|a| a.is_ascii()) {
        out.push(cause(
            "non-ascii-host",
            "The host has non-ASCII characters: WHATWG converts it to Punycode (IDNA, `xn--`), Go percent-encodes its bytes, and RFC 3986 and Python keep it as written.".into(),
        ));
    }

    // Dot segments in the base's own path.
    let base_path = uriref::parse(base).path;
    if base_path.split('/').any(|seg| matches!(seg.to_ascii_lowercase().as_str(), "." | ".." | "%2e" | ".%2e" | "%2e." | "%2e%2e")) {
        out.push(cause(
            "base-dot-segments",
            "The base's own path has `.` or `..` segments: WHATWG removes them when it parses the base, before resolving, while RFC 3986, Python and Go merge the reference with the base's path as written, so the segments act differently.".into(),
        ));
    }

    // Python: `..` removed the root of a path without a host.
    if let Some(Reading { python_step: Some(JoinStep::Merged { .. }), result: Ok(url), .. }) = get(Reader::Python) {
        let p = uriref::parse(url);
        if p.authority.is_none() && !p.path.starts_with('/') && (base_path.starts_with('/') || before_query(&trimmed).starts_with('/')) {
            out.push(cause(
                "python-root-lost",
                format!(
                    "Python's urljoin lets `..` remove the root `/` of a path that has no host, so the result {} has lost its leading `/`.",
                    quote(url)
                ),
            ));
        }
    }

    // file: drive letters.
    if has(Reader::Whatwg) && whatwg_base_scheme(base).as_deref() == Some("file") {
        let drive = |t: &str| {
            let b = t.trim_start_matches(['/', '\\']).as_bytes();
            b.len() >= 2 && b[0].is_ascii_alphabetic() && (b[1] == b':' || b[1] == b'|') && (b.len() == 2 || matches!(b[2], b'/' | b'\\' | b'?' | b'#'))
        };
        if drive(&trimmed) || drive(base_path) {
            out.push(cause(
                "file-drive-letter",
                "In file: URLs WHATWG treats a Windows drive letter (`C:`, also written `C|`) as the root: a reference starting with `/` stays on the base's drive and `..` cannot climb above it; the other readers treat the drive as an ordinary path segment.".into(),
            ));
        }
    }
    out
}

// ---------------------------------------------------------------------------
// sentences and the handler
// ---------------------------------------------------------------------------

/// One sentence for one reference over every reader's answer.
fn explain(reference: &str, readings: &[Reading]) -> String {
    let shown = if reference.is_empty() { "the empty reference".to_string() } else { quote(reference) };
    let mut groups: Vec<(Result<&str, ()>, Vec<&str>)> = Vec::new();
    for r in readings {
        let key = r.result.as_deref().map_err(|_| ());
        match groups.iter_mut().find(|(k, _)| *k == key) {
            Some(g) => g.1.push(r.reader.name()),
            None => groups.push((key, vec![r.reader.name()])),
        }
    }
    if groups.len() == 1 {
        let who = if readings.len() == 1 { readings[0].reader.name().to_string() } else { "Every reader".to_string() };
        return match &readings[0].result {
            Ok(url) => format!("{who} resolves {shown} to {}.", quote(url)),
            Err(_) => {
                let reasons: Vec<String> =
                    readings.iter().map(|r| format!("{}: {}", r.reader.name(), r.result.as_ref().err().map_or("", |e| e))).collect();
                format!("No reader can resolve {shown} ({}).", reasons.join("; "))
            }
        };
    }
    let parts: Vec<String> = groups
        .iter()
        .map(|(k, names)| match k {
            Ok(url) => format!("{} {} {}", join_names(names), if names.len() == 1 { "gives" } else { "give" }, quote(url)),
            Err(()) => {
                let reasons: Vec<String> = readings
                    .iter()
                    .filter(|r| names.contains(&r.reader.name()))
                    .map(|r| r.result.as_ref().err().cloned().unwrap_or_default())
                    .collect();
                format!("{} {} ({})", join_names(names), if names.len() == 1 { "fails" } else { "fail" }, reasons.join("; "))
            }
        })
        .collect();
    format!("The readers disagree on {shown}: {}.", parts.join("; "))
}

fn answer_json(r: &Reading) -> Json {
    obj(vec![
        ("reader", s(r.reader.name())),
        ("result", r.result.as_ref().map_or(null(), |u| s(u.clone()))),
        ("error", r.result.as_ref().err().map_or(null(), |e| s(e.clone()))),
    ])
}

fn url_handler(args: &Json) -> ToolResult {
    let base = get_str(args, "base").unwrap_or_default().to_string();
    let references = get_strings(args, "references");
    let names = get_strings(args, "readers");
    let chosen: Vec<Reader> = if names.is_empty() {
        Reader::ALL.to_vec()
    } else {
        let mut picked = Vec::new();
        for name in names {
            match Reader::from_name(name) {
                Some(r) => picked.push(r),
                None => return ToolResult::error(format!("unknown reader {name:?}")),
            }
        }
        Reader::ALL.into_iter().filter(|r| picked.contains(r)).collect()
    };

    let base_errors: Vec<Json> = chosen
        .iter()
        .filter_map(|&r| base_error(r, &base).map(|e| obj(vec![("reader", s(r.name())), ("error", s(e))])))
        .collect();

    let mut results = Vec::new();
    let (mut same, mut differ, mut failed) = (0usize, 0usize, 0usize);
    let mut differ_named: Vec<String> = Vec::new();
    let mut explanations: Vec<String> = Vec::new();
    let mut first_cause: Option<String> = None;
    for reference in &references {
        let readings: Vec<Reading> = chosen.iter().map(|&r| read(r, &base, reference)).collect();
        let agree = readings.windows(2).all(|w| w[0].result.is_ok() == w[1].result.is_ok() && (w[0].result.is_err() || w[0].result == w[1].result));
        let verdict = match (agree, readings[0].result.is_ok()) {
            (false, _) => {
                differ += 1;
                differ_named.push(if reference.is_empty() { "the empty reference".into() } else { quote(reference) });
                "readers_disagree"
            }
            (true, true) => {
                same += 1;
                "same"
            }
            (true, false) => {
                failed += 1;
                "error"
            }
        };
        let explanation = explain(reference, &readings);
        let found = if agree { Vec::new() } else { causes(&base, reference, &readings) };
        if first_cause.is_none() {
            first_cause = found.first().map(|(_, m)| m.clone());
        }
        explanations.push(explanation.clone());
        results.push(obj(vec![
            ("reference", s(*reference)),
            ("verdict", s(verdict)),
            ("agree", b(agree)),
            ("explanation", s(explanation)),
            ("answers", arr(readings.iter().map(answer_json).collect())),
            ("differences", arr(differences(&readings))),
            ("causes", arr(found.into_iter().map(|(id, m)| obj(vec![("id", s(id)), ("message", s(m))])).collect())),
        ]));
    }

    let summary = if references.len() == 1 {
        let mut text = explanations.pop().unwrap_or_default();
        if let Some(first) = first_cause {
            text.push(' ');
            text.push_str(&first);
        }
        text
    } else if differ == 0 && failed == 0 {
        format!(
            "Every reader resolves all {} references against {} the same way.",
            references.len(),
            quote(&base)
        )
    } else {
        let mut text = format!(
            "{} references against {}: {} resolve the same in every reader, {} differently",
            references.len(),
            quote(&base),
            same,
            differ
        );
        if differ > 0 {
            let shown: Vec<String> = differ_named.iter().take(MAX_NAMED).cloned().collect();
            text.push_str(&format!(
                " ({}{})",
                shown.join(", "),
                if differ > MAX_NAMED { format!(" and {} more", differ - MAX_NAMED) } else { String::new() }
            ));
        }
        text.push_str(&format!(", {failed} fail in every reader."));
        text
    };

    let structured = obj(vec![
        ("base", s(base.clone())),
        (
            "readers",
            arr(chosen.iter().map(|r| obj(vec![("name", s(r.name())), ("covers", s(r.covers()))])).collect()),
        ),
        ("base_errors", arr(base_errors)),
        ("counts", obj(vec![("same", n(same)), ("readers_disagree", n(differ)), ("error", n(failed))])),
        ("results", arr(results)),
    ]);
    ToolResult::ok(summary, structured)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pct_decode_handles_edges() {
        assert_eq!(pct_decode("%41%"), b"A%");
        assert_eq!(pct_decode("%4"), b"%4");
        assert_eq!(pct_decode("a%2fb"), b"a/b");
    }

    #[test]
    fn default_port_folding() {
        assert_eq!(without_default_port("Example.COM:80", "http"), "example.com");
        assert_eq!(without_default_port("h:8080", "http"), "h:8080");
        assert_eq!(without_default_port("h:443", "http"), "h:443");
    }
}
