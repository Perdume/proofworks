//! # corsguard
//!
//! What a browser does with a cross-origin `fetch()`, decided from the request
//! and the response headers alone, step by step as Chromium 158 runs the Fetch
//! standard's CORS protocol:
//!
//! 1. does the request need a **preflight**, and what does the `OPTIONS`
//!    request carry (`Access-Control-Request-Method`/`-Headers`, `Origin`);
//! 2. does the **preflight response** pass (CORS check, ok status, no redirect,
//!    `Access-Control-Allow-Methods`/`-Headers` parse and cover the request);
//! 3. does each **redirect** and the **final response** pass the CORS check,
//!    with the tainted `null` origin after a cross-origin redirect;
//! 4. which **response headers** JavaScript can read
//!    (`Access-Control-Expose-Headers`, the safelisted names, `*`).
//!
//! A blocked request comes back with the failing step, Chromium's error name,
//! the exact console message Chromium prints, and the response headers that fix
//! it. Every rule was checked against Chromium itself (Playwright, thousands of
//! generated cases, `tests/oracle.rs`); where Chromium departs from the Fetch
//! standard the verdict says so ([`Note`]).
//!
//! ```
//! use corsguard::{evaluate, Credentials, Exchange, Hop, Outcome, Scenario};
//!
//! let mut s = Scenario::new("https://app.example", "https://api.example/items");
//! s.method = "PUT".into();
//! s.headers.push(("Content-Type".into(), "application/json".into()));
//! s.credentials = Credentials::Include;
//! s.hops.push(Hop {
//!     preflight: Some(Exchange::new(204, &[("Access-Control-Allow-Origin", "*")])),
//!     response: None,
//! });
//! let v = evaluate(&s);
//! let Outcome::Blocked(b) = &v.outcome else { panic!() };
//! assert_eq!(b.error.name(), "PreflightWildcardOriginNotAllowed");
//! assert!(b.message.ends_with("must not be the wildcard '*' when the request's credentials mode is 'include'."));
//! assert!(b.fixes.iter().any(|f| f.header == "Access-Control-Allow-Origin" && f.value == "https://app.example"));
//! ```
#![no_std]
#![forbid(unsafe_code)]

extern crate alloc;
#[cfg(feature = "std")]
extern crate std;

pub mod headers;
pub mod json;
pub mod message;
mod scenario_json;
pub mod url;

use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec;
use alloc::vec::Vec;

use headers::{HeaderList, MaxAge, ResponseHeaders, UnsafeHeader, UnsafeReason, from_latin1, latin1};
pub use message::CorsError;
pub use url::{AddressSpace, Origin, Url, UrlError};

/// The `credentials` option of `fetch()` (`withCredentials` for XHR is
/// `Include` / `SameOrigin`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Credentials {
    Omit,
    #[default]
    SameOrigin,
    Include,
}

impl Credentials {
    pub fn name(self) -> &'static str {
        match self {
            Credentials::Omit => "omit",
            Credentials::SameOrigin => "same-origin",
            Credentials::Include => "include",
        }
    }

    pub fn parse(s: &str) -> Option<Credentials> {
        match s {
            "omit" => Some(Credentials::Omit),
            "same-origin" => Some(Credentials::SameOrigin),
            "include" => Some(Credentials::Include),
            _ => None,
        }
    }
}

/// The request body, for the `Content-Type` that `fetch()` adds when the page
/// sets none.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Body {
    #[default]
    None,
    /// A string: `text/plain;charset=UTF-8`.
    Text,
    /// `URLSearchParams`: `application/x-www-form-urlencoded;charset=UTF-8`.
    UrlSearchParams,
    /// `FormData`: `multipart/form-data; boundary=----WebKitFormBoundary…`.
    FormData,
    /// A `Blob` / `File` with this `type` (lower-cased by the Blob constructor;
    /// empty or non-printable types add no `Content-Type`).
    Blob(String),
    /// `ArrayBuffer`, typed array, `DataView`: no `Content-Type`.
    Bytes,
}

impl Body {
    pub fn parse(s: &str) -> Option<Body> {
        Some(match s {
            "none" | "" => Body::None,
            "text" | "string" | "json" => Body::Text,
            "urlencoded" | "urlsearchparams" => Body::UrlSearchParams,
            "formdata" | "form-data" | "multipart" => Body::FormData,
            "arraybuffer" | "bytes" => Body::Bytes,
            _ => Body::Blob(s.strip_prefix("blob:")?.to_string()),
        })
    }

    pub fn name(&self) -> String {
        match self {
            Body::None => "none".into(),
            Body::Text => "text".into(),
            Body::UrlSearchParams => "urlencoded".into(),
            Body::FormData => "formdata".into(),
            Body::Blob(t) => format!("blob:{t}"),
            Body::Bytes => "arraybuffer".into(),
        }
    }

    fn content_type(&self) -> Option<String> {
        match self {
            Body::None | Body::Bytes => None,
            Body::Text => Some("text/plain;charset=UTF-8".into()),
            Body::UrlSearchParams => Some("application/x-www-form-urlencoded;charset=UTF-8".into()),
            Body::FormData => Some(format!("multipart/form-data; boundary=----WebKitFormBoundary{}", "x".repeat(16))),
            Body::Blob(t) => {
                if t.is_empty() || !t.chars().all(|c| (' '..='~').contains(&c)) {
                    None
                } else {
                    Some(t.to_ascii_lowercase())
                }
            }
        }
    }
}

/// One HTTP response (preflight, redirect or final): status and header lines.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Exchange {
    pub status: u16,
    pub headers: Vec<(String, String)>,
}

impl Exchange {
    pub fn new(status: u16, headers: &[(&str, &str)]) -> Exchange {
        Exchange { status, headers: headers.iter().map(|(n, v)| (n.to_string(), v.to_string())).collect() }
    }

    fn response_headers(&self) -> ResponseHeaders {
        ResponseHeaders {
            lines: self
                .headers
                .iter()
                .map(|(n, v)| (latin1(n).unwrap_or_else(|| n.as_bytes().to_vec()), latin1(v).unwrap_or_else(|| v.as_bytes().to_vec())))
                .collect(),
        }
    }

    fn is_redirect(&self) -> bool {
        matches!(self.status, 301 | 302 | 303 | 307 | 308) && self.response_headers().get("location").is_some()
    }
}

/// One URL of the request: the preflight response the server gives there (if
/// a preflight is sent) and the response to the request itself (a redirect
/// moves on to the next hop).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Hop {
    pub preflight: Option<Exchange>,
    pub response: Option<Exchange>,
}

/// Chrome's Local Network Access permission for the page.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Permission {
    /// Not decided yet: Chrome asks the user; the verdict shows what happens
    /// when the user does not allow it.
    #[default]
    Prompt,
    Granted,
    Denied,
}

/// A `fetch()` from a page, plus what the server(s) answer.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Scenario {
    /// The page's origin (`https://app.example`) or `null` (sandboxed page).
    pub origin: String,
    pub url: String,
    pub method: String,
    /// Request headers in the order the page sets them.
    pub headers: Vec<(String, String)>,
    pub credentials: Credentials,
    pub body: Body,
    /// Responses per URL; hop 0 is `url`, hop k+1 the target of hop k's redirect.
    pub hops: Vec<Hop>,
    /// The page's IP address space; default: from the origin's host (IP
    /// literal, `localhost`, `.local`), other names count as public.
    pub page_space: Option<AddressSpace>,
    /// Address spaces of request origins (`https://api.example` -> local),
    /// like Chromium's `--ip-address-space-overrides`; default: from the URL's
    /// host the same way as `page_space`.
    pub spaces: Vec<(String, AddressSpace)>,
    pub local_network: Permission,
    /// Response headers the page wants to read (to say whether it can).
    pub read: Vec<String>,
}

impl Scenario {
    pub fn new(origin: &str, url: &str) -> Scenario {
        Scenario { origin: origin.into(), url: url.into(), method: "GET".into(), ..Scenario::default() }
    }
}

/// Why `fetch()` needs a preflight.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PreflightReason {
    /// The method is not GET, HEAD or POST.
    Method(String),
    /// A header that is not CORS-safelisted.
    Header(UnsafeHeader),
}

/// One request that goes out on the network.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NetRequest {
    pub hop: usize,
    pub preflight: bool,
    pub method: String,
    pub url: String,
    /// The `Origin` header (`null` after a cross-origin redirect), if sent.
    pub origin: Option<String>,
    /// `Access-Control-Request-Method` (preflight only).
    pub request_method: Option<String>,
    /// `Access-Control-Request-Headers` (preflight only, if any).
    pub request_headers: Option<String>,
}

/// A step of the Fetch CORS algorithm and how it went.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Step {
    pub hop: usize,
    pub name: &'static str,
    pub passed: bool,
    pub detail: String,
}

/// The request as `fetch()` sends it after `Headers` processing.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Prepared {
    pub method: String,
    /// Final header list (name as first set, value; repeated names combined).
    pub headers: Vec<(String, String)>,
    /// Headers `fetch()` silently dropped, with the reason.
    pub dropped: Vec<(String, &'static str)>,
    /// `Content-Type` added from the body, if any.
    pub implied_content_type: Option<String>,
}

/// A response header to add or change.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Fix {
    /// Which response: `preflight` (the OPTIONS answer) or `response`.
    pub on: &'static str,
    pub hop: usize,
    pub header: String,
    pub value: String,
    pub why: String,
}

/// A failed `fetch()`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Block {
    pub hop: usize,
    /// `preflight`, `redirect`, `response`, `redirect-location` or `local-network`.
    pub stage: &'static str,
    pub error: CorsError,
    /// The value Chromium names in the message (bytes as Latin-1).
    pub hint: String,
    /// Chromium's console message, exactly.
    pub message: String,
    /// For `HeaderDisallowedByPreflightResponse`: every request header the
    /// preflight response does not allow. Chromium names one of them, picked
    /// by its internal hash order; `hint` is the first in sorted order.
    pub disallowed_headers: Vec<String>,
    pub fixes: Vec<Fix>,
}

/// What happened.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Outcome {
    /// `fetch()` threw before sending anything (`TypeError`): message text after
    /// "Failed to execute 'fetch' on 'Window': " (or `'append' on 'Headers'`).
    InvalidRequest(String),
    /// JavaScript gets the response.
    Readable {
        hop: usize,
        status: u16,
        url: String,
        /// `false` for a same-origin response (no CORS involved).
        cors: bool,
        /// Header names `response.headers` shows, sorted, lower-case.
        exposed: Vec<String>,
        /// Response header names JavaScript cannot read.
        hidden: Vec<String>,
        /// Requested (`read`) headers JavaScript cannot read, with fixes.
        unreadable: Vec<String>,
        fixes: Vec<Fix>,
    },
    Blocked(Block),
    /// Not a CORS failure: `TypeError: Failed to fetch` without a CORS
    /// message (too many redirects, unusable redirect location).
    NetworkError(String),
    /// The scenario stops before an answer: this hop's preflight response or
    /// response was not given.
    Incomplete { hop: usize, needs: &'static str },
}

/// Something worth knowing that is not a failure (or explains one).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Note {
    pub hop: usize,
    pub text: String,
}

/// Preflight cache information for one preflight.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CacheInfo {
    pub hop: usize,
    pub max_age: MaxAge,
}

/// Everything corsguard decided about a scenario.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Verdict {
    pub origin: String,
    pub request: Prepared,
    pub cross_origin: bool,
    pub preflight_reasons: Vec<PreflightReason>,
    pub network: Vec<NetRequest>,
    pub steps: Vec<Step>,
    pub cache: Vec<CacheInfo>,
    pub outcome: Outcome,
    pub notes: Vec<Note>,
}

impl Verdict {
    pub fn blocked(&self) -> Option<&Block> {
        match &self.outcome {
            Outcome::Blocked(b) => Some(b),
            _ => None,
        }
    }

    /// The console message, if Chromium prints one.
    pub fn console(&self) -> Option<&str> {
        self.blocked().map(|b| b.message.as_str())
    }
}

/// Chromium's preflight cache entry.
#[derive(Clone, Debug)]
struct CacheEntry {
    origin: String,
    url: String,
    credentials: bool,
    methods: Vec<Vec<u8>>,
    headers: Vec<Vec<u8>>,
}

/// Several fetches from one page, sharing Chromium's preflight cache (all at
/// the same moment: an entry with a Max-Age of 1 second or more is still fresh).
#[derive(Clone, Debug, Default)]
pub struct Session {
    cache: Vec<CacheEntry>,
}

/// Decides one scenario with an empty preflight cache.
pub fn evaluate(s: &Scenario) -> Verdict {
    Session::default().fetch(s)
}

const BODY_HEADERS: [&str; 4] = ["content-encoding", "content-language", "content-location", "content-type"];

/// Client-hint request headers whose permissions-policy feature defaults to
/// `self` (Chromium `permissions_policy_features.json5`); `save-data` is
/// enabled for all and stays.
const SELF_HINTS: [&str; 7] = ["device-memory", "dpr", "width", "viewport-width", "rtt", "downlink", "ect"];

fn method_token_ok(m: &str) -> bool {
    headers::is_token(m.as_bytes())
}

/// `fetch()`'s method and header processing.
fn prepare(s: &Scenario) -> Result<(Prepared, HeaderList), String> {
    // The headers are first collected as a `Headers` object would (guard
    // "none": values normalized, repeated names combined with ", "), then the
    // Request constructor copies each combined pair, dropping forbidden ones.
    let mut raw = HeaderList::default();
    for (n, v) in &s.headers {
        let (Some(nb), Some(vb)) = (latin1(n), latin1(v)) else {
            return Err("String contains non ISO-8859-1 code point.".into());
        };
        let vb = headers::trim_http_ws(&vb);
        if !headers::is_token(&nb) {
            return Err("Invalid name".into());
        }
        if vb.iter().any(|&c| c == 0 || c == b'\n' || c == b'\r') {
            return Err("Invalid value".into());
        }
        raw.append(&nb, vb);
    }
    let mut list = HeaderList::default();
    let mut dropped = Vec::new();
    for (nb, vb) in &raw.entries {
        let vb = headers::trim_http_ws(vb);
        if let Some(why) = headers::forbidden_reason(nb, vb) {
            dropped.push((from_latin1(nb), why));
            continue;
        }
        list.append(nb, vb);
    }
    let m = s.method.as_str();
    if !method_token_ok(m) {
        return Err(format!("'{m}' is not a valid HTTP method."));
    }
    let upper = m.to_ascii_uppercase();
    if matches!(upper.as_str(), "CONNECT" | "TRACE" | "TRACK") {
        return Err(format!("'{m}' HTTP method is unsupported."));
    }
    let method = if matches!(upper.as_str(), "DELETE" | "GET" | "HEAD" | "OPTIONS" | "POST" | "PUT") { upper } else { m.to_string() };
    let mut implied = None;
    if s.body != Body::None {
        if method == "GET" || method == "HEAD" {
            return Err("Request with GET/HEAD method cannot have body.".into());
        }
        if !list.has("content-type") {
            if let Some(ct) = s.body.content_type() {
                list.append(b"Content-Type", ct.as_bytes());
                implied = Some(ct);
            }
        }
    }
    let prepared = Prepared {
        method,
        headers: list.entries.iter().map(|(n, v)| (from_latin1(n), from_latin1(v))).collect(),
        dropped,
        implied_content_type: implied,
    };
    Ok((prepared, list))
}

fn is_safelisted_method(m: &str) -> bool {
    matches!(m.to_ascii_uppercase().as_str(), "GET" | "HEAD" | "POST")
}

/// GURL::is_valid for an `Access-Control-Allow-Origin` value that is not the
/// origin (only decides between "invalid value" and "mismatch" wording).
fn gurl_valid(v: &[u8]) -> bool {
    let Ok(s) = core::str::from_utf8(v) else { return false };
    // The URL parser first strips leading/trailing C0 controls and spaces and
    // removes tabs and newlines.
    let s: String = s.trim_matches(|c: char| c <= ' ').chars().filter(|&c| c != '\t' && c != '\n' && c != '\r').collect();
    let s = s.as_str();
    let Some(colon) = s.find(':') else { return false };
    let scheme = &s[..colon];
    let sb = scheme.as_bytes();
    if sb.is_empty() || !sb[0].is_ascii_alphabetic() || !sb.iter().all(|c| c.is_ascii_alphanumeric() || b"+-.".contains(c)) {
        return false;
    }
    let scheme = scheme.to_ascii_lowercase();
    if matches!(scheme.as_str(), "http" | "https" | "ws" | "wss" | "ftp") {
        if s.bytes().any(|c| c < 0x20) {
            return false;
        }
        Url::parse(&s.replacen(&s[..colon], "http", 1)).is_ok()
    } else {
        true
    }
}

/// `network::cors::CheckAccess`: Allow-Origin, then Allow-Credentials.
fn check_access(h: &ResponseHeaders, credentials: Credentials, origin: &Origin) -> Result<(), (CorsError, Vec<u8>)> {
    let acao = h.get("access-control-allow-origin");
    match acao.as_deref() {
        Some(b"*") => {
            if credentials == Credentials::Include {
                return Err((CorsError::WildcardOriginNotAllowed, Vec::new()));
            }
            return Ok(());
        }
        None => return Err((CorsError::MissingAllowOriginHeader, Vec::new())),
        Some(v) if v != origin.serialize().as_bytes() => {
            if v.iter().any(|&c| c == b' ' || c == b',') {
                return Err((CorsError::MultipleAllowOriginValues, v.to_vec()));
            }
            if v == b"null" {
                return Err((CorsError::AllowOriginMismatch, v.to_vec()));
            }
            if !gurl_valid(v) {
                return Err((CorsError::InvalidAllowOriginValue, v.to_vec()));
            }
            return Err((CorsError::AllowOriginMismatch, v.to_vec()));
        }
        Some(_) => {}
    }
    if credentials == Credentials::Include {
        let acac = h.get("access-control-allow-credentials");
        if acac.as_deref() != Some(b"true") {
            return Err((CorsError::InvalidAllowCredentials, acac.unwrap_or_default()));
        }
    }
    Ok(())
}

fn space_of(over: Option<AddressSpace>, host: Option<&url::Host>) -> AddressSpace {
    over.or_else(|| host.and_then(AddressSpace::of_host)).unwrap_or(AddressSpace::Public)
}

fn potentially_trustworthy(o: &Origin) -> bool {
    match o {
        Origin::Opaque => true,
        Origin::Tuple { scheme, host, .. } => {
            scheme == "https"
                || matches!(AddressSpace::of_host(host), Some(AddressSpace::Loopback))
                    && !matches!(host, url::Host::Domain(d) if d.ends_with(".local"))
        }
    }
}

struct Run<'a> {
    s: &'a Scenario,
    origin: Origin,
    initial: String,
    steps: Vec<Step>,
    notes: Vec<Note>,
    network: Vec<NetRequest>,
    cache: Vec<CacheInfo>,
}

impl Run<'_> {
    fn step(&mut self, hop: usize, name: &'static str, passed: bool, detail: impl Into<String>) {
        self.steps.push(Step { hop, name, passed, detail: detail.into() });
    }

    fn note(&mut self, hop: usize, text: impl Into<String>) {
        self.notes.push(Note { hop, text: text.into() });
    }

    fn block(&self, hop: usize, stage: &'static str, error: CorsError, hint: &[u8], last_url: &str, space: Option<AddressSpace>) -> Block {
        let reason = error.reason(hint, space);
        Block {
            hop,
            stage,
            error,
            hint: from_latin1(hint),
            message: message::console_message(&reason, &self.initial, last_url, &self.origin.serialize()),
            disallowed_headers: Vec::new(),
            fixes: Vec::new(),
        }
    }
}

fn access_fixes(on: &'static str, hop: usize, e: CorsError, origin_value: &str, credentials: Credentials) -> Vec<Fix> {
    use CorsError::*;
    let mut f = Vec::new();
    let acao = |why: &str| Fix { on, hop, header: "Access-Control-Allow-Origin".into(), value: origin_value.into(), why: why.into() };
    let acac = || Fix {
        on,
        hop,
        header: "Access-Control-Allow-Credentials".into(),
        value: "true".into(),
        why: "credentials mode is 'include': exactly `true`, lower case".into(),
    };
    let vary = || Fix {
        on,
        hop,
        header: "Vary".into(),
        value: "Origin".into(),
        why: "the value depends on the request's Origin; keeps caches from serving it to other origins".into(),
    };
    match e.preflight_variant_base() {
        WildcardOriginNotAllowed => {
            f.push(acao("`*` is refused when credentials are included: echo the exact origin"));
            f.push(acac());
            f.push(vary());
        }
        MissingAllowOriginHeader | MultipleAllowOriginValues | InvalidAllowOriginValue | AllowOriginMismatch => {
            let why = if origin_value == "null" {
                "the request's origin is `null` (sandboxed page or a cross-origin redirect); only `null` or `*` match"
            } else {
                "one origin, exactly as serialized: scheme://host[:port], no path, no trailing slash"
            };
            f.push(acao(why));
            if credentials == Credentials::Include {
                f.push(acac());
            }
            f.push(vary());
        }
        InvalidAllowCredentials => f.push(acac()),
        _ => {}
    }
    f
}

impl CorsError {
    fn preflight_variant_base(self) -> CorsError {
        use CorsError::*;
        match self {
            PreflightWildcardOriginNotAllowed => WildcardOriginNotAllowed,
            PreflightMissingAllowOriginHeader => MissingAllowOriginHeader,
            PreflightMultipleAllowOriginValues => MultipleAllowOriginValues,
            PreflightInvalidAllowOriginValue => InvalidAllowOriginValue,
            PreflightAllowOriginMismatch => AllowOriginMismatch,
            PreflightInvalidAllowCredentials => InvalidAllowCredentials,
            e => e,
        }
    }
}

impl Session {
    pub fn new() -> Session {
        Session::default()
    }

    /// Decides one scenario; a successful preflight is cached for the next.
    pub fn fetch(&mut self, s: &Scenario) -> Verdict {
        let fail = |origin: String, request: Prepared, outcome: Outcome| Verdict {
            origin,
            request,
            cross_origin: false,
            preflight_reasons: Vec::new(),
            network: Vec::new(),
            steps: Vec::new(),
            cache: Vec::new(),
            outcome,
            notes: Vec::new(),
        };
        let origin = match Origin::parse(&s.origin) {
            Ok(o) => o,
            Err(e) => return fail(s.origin.clone(), Prepared::default(), Outcome::InvalidRequest(format!("page origin: {e}"))),
        };
        let mut url = match Url::parse(&s.url) {
            Ok(u) => u,
            Err(e) => return fail(origin.serialize(), Prepared::default(), Outcome::InvalidRequest(format!("request URL: {e}"))),
        };
        let (prepared, mut list) = match prepare(s) {
            Ok(p) => p,
            Err(e) => return fail(origin.serialize(), Prepared::default(), Outcome::InvalidRequest(e)),
        };
        if url.has_credentials() {
            let msg = format!("Request cannot be constructed from a URL that includes credentials: {url}");
            return fail(origin.serialize(), prepared, Outcome::InvalidRequest(msg));
        }
        let mut run = Run {
            s,
            origin: origin.clone(),
            initial: url.serialize(),
            steps: Vec::new(),
            notes: Vec::new(),
            network: Vec::new(),
            cache: Vec::new(),
        };
        for (n, why) in &prepared.dropped {
            run.note(0, format!("fetch() drops the {n} header without an error: {why}"));
        }
        let mut method = prepared.method.clone();
        let mut cors_flag = false;
        let mut tainted = false;
        let mut redirects = 0;
        let mut preflight_reasons = Vec::new();
        let mut cross_origin = false;
        // An opaque origin says nothing about where the page was served from.
        let page_space = if origin.is_opaque() && s.page_space.is_none() { None } else { Some(space_of(s.page_space, origin.host())) };
        let secure = potentially_trustworthy(&origin);
        let mut hop = 0usize;
        let outcome = loop {
            let here = url.origin();
            if !cors_flag && !origin.same_origin(&here) {
                cors_flag = true;
                cross_origin = true;
            }
            let eff = if tainted { Origin::Opaque } else { origin.clone() };
            let url_s = url.serialize();
            // Local Network Access (Chrome): a public page reaching a local or
            // loopback address needs the user's permission.
            let here_s = here.serialize();
            let over = s.spaces.iter().find(|(o, _)| Origin::parse(o).map(|o| o.serialize()).as_deref() == Ok(here_s.as_str())).map(|(_, sp)| *sp);
            let target_space = space_of(over, Some(&url.host));
            if page_space == Some(AddressSpace::Public) && target_space != AddressSpace::Public {
                if !secure {
                    run.step(hop, "local network access", false, "insecure page reaching a more private address space");
                    let mut b = run.block(hop, "local-network", CorsError::InsecureLocalNetwork, b"", &url_s, Some(target_space));
                    b.fixes.push(Fix {
                        on: "page",
                        hop,
                        header: "(secure context)".into(),
                        value: "https".into(),
                        why: "no response header helps: serve the page over HTTPS (then the user's local-network permission decides), or serve the API from a public address".into(),
                    });
                    break Outcome::Blocked(b);
                }
                match s.local_network {
                    Permission::Granted => {
                        run.step(hop, "local network access", true, format!("public page -> {} address: permission granted", target_space.name()));
                    }
                    p => {
                        run.step(hop, "local network access", false, format!("public page -> {} address: needs the user's permission", target_space.name()));
                        if p == Permission::Prompt {
                            run.note(hop, "Chrome shows a Local Network Access prompt; this is the result when the user does not allow it");
                        }
                        let mut b = run.block(hop, "local-network", CorsError::LocalNetworkAccessPermissionDenied, b"", &url_s, Some(target_space));
                        b.fixes.push(Fix {
                            on: "page",
                            hop,
                            header: "(permission)".into(),
                            value: "local-network-access".into(),
                            why: "the user must allow the site to access the local network, or serve the API from a public address".into(),
                        });
                        break Outcome::Blocked(b);
                    }
                }
            }
            // Preflight?
            let unsafe_h = headers::unsafe_headers(&list);
            let method_unsafe = !is_safelisted_method(&method);
            if cors_flag && (method_unsafe || !unsafe_h.is_empty()) {
                if hop == 0 || preflight_reasons.is_empty() {
                    preflight_reasons.clear();
                    if method_unsafe {
                        preflight_reasons.push(PreflightReason::Method(method.clone()));
                    }
                    preflight_reasons.extend(unsafe_h.iter().cloned().map(PreflightReason::Header));
                }
                let mut names: Vec<String> = unsafe_h.iter().map(|u| u.name.clone()).collect();
                names.sort();
                names.dedup();
                let acrh = if names.is_empty() { None } else { Some(names.join(",")) };
                let include = s.credentials == Credentials::Include;
                let key_origin = eff.serialize();
                let cached = self.cache.iter().rev().find(|e| e.origin == key_origin && e.url == url_s).cloned();
                let hit = cached.as_ref().is_some_and(|e| {
                    !(include && !e.credentials)
                        && (e.methods.iter().any(|m| m.as_slice() == method.as_bytes())
                            || is_safelisted_method(&method)
                            || (!e.credentials && e.methods.iter().any(|m| m.as_slice() == b"*")))
                                && ((!e.credentials
                            && e.headers.iter().any(|h| h.as_slice() == b"*")
                            // The cache always applies the non-wildcard rule:
                            // `*` does not cover Authorization here.
                            && (!list.has("authorization") || e.headers.iter().any(|h| h.as_slice() == b"authorization")))
                            || unsafe_h.iter().all(|u| e.headers.iter().any(|h| h.as_slice() == u.name.as_bytes())))
                });
                if hit {
                    run.step(hop, "preflight cache", true, "a cached preflight result covers this request: no OPTIONS request");
                } else {
                    run.network.push(NetRequest {
                        hop,
                        preflight: true,
                        method: "OPTIONS".into(),
                        url: url_s.clone(),
                        origin: Some(key_origin.clone()),
                        request_method: Some(method.clone()),
                        request_headers: acrh.clone(),
                    });
                    let Some(pre) = s.hops.get(hop).and_then(|h| h.preflight.as_ref()) else {
                        break Outcome::Incomplete { hop, needs: "preflight" };
                    };
                    match self.preflight(&mut run, hop, pre, &method, &list, &unsafe_h, &eff, &url_s) {
                        Ok(entry) => {
                            if let Some(e) = entry {
                                self.cache.retain(|x| !(x.origin == e.origin && x.url == e.url));
                                self.cache.push(e);
                            }
                        }
                        Err(mut b) => {
                            // Everything else this preflight response gets
                            // wrong, so one round of edits is enough.
                            for f in preflight_fixes(hop, pre, &method, &unsafe_h, &eff, s.credentials) {
                                if !b.fixes.iter().any(|x| x.header == f.header) {
                                    b.fixes.push(f);
                                }
                            }
                            break Outcome::Blocked(b);
                        }
                    }
                }
            }
            // The request itself.
            let send_origin = cors_flag || !(method == "GET" || method == "HEAD");
            run.network.push(NetRequest {
                hop,
                preflight: false,
                method: method.clone(),
                url: url_s.clone(),
                origin: if send_origin { Some(eff.serialize()) } else { None },
                request_method: None,
                request_headers: None,
            });
            let Some(resp) = s.hops.get(hop).and_then(|h| h.response.as_ref()) else {
                break Outcome::Incomplete { hop, needs: "response" };
            };
            let rh = resp.response_headers();
            if resp.is_redirect() {
                if cors_flag {
                    if let Err((e, hint)) = check_access(&rh, s.credentials, &eff) {
                        run.step(hop, "CORS check on the redirect", false, e.name());
                        let mut b = run.block(hop, "redirect", e, &hint, &url_s, None);
                        b.fixes = access_fixes("response", hop, e, &eff.serialize(), s.credentials);
                        break Outcome::Blocked(b);
                    }
                    run.step(hop, "CORS check on the redirect", true, format!("{} redirect passes", resp.status));
                }
                redirects += 1;
                if redirects > 20 {
                    break Outcome::NetworkError("more than 20 redirects (net::ERR_TOO_MANY_REDIRECTS)".into());
                }
                let loc = from_latin1(&rh.get("location").unwrap_or_default());
                let next = match url.resolve(&loc) {
                    Ok(u) => u,
                    Err(e) => break Outcome::NetworkError(format!("unusable redirect location '{loc}': {e}")),
                };
                if next.has_credentials() && !(tainted || !origin.same_origin(&next.origin()) || cors_flag) {
                    // Same-origin request, same-origin target: no CORS error,
                    // but Chromium refuses to follow it.
                    break Outcome::NetworkError("redirect to a URL with credentials".into());
                }
                if next.has_credentials() {
                    run.step(hop, "redirect location", false, "the Location URL has a username or password");
                    let mut b = run.block(hop, "redirect-location", CorsError::RedirectContainsCredentials, b"", &url_s, None);
                    b.fixes.push(Fix {
                        on: "response",
                        hop,
                        header: "Location".into(),
                        value: next.to_string().replacen(&format!("{}@", userinfo(&next)), "", 1),
                        why: "cross-origin redirects must not carry credentials in the URL".into(),
                    });
                    break Outcome::Blocked(b);
                }
                // Fetch "HTTP-redirect fetch" step 13: Authorization does not
                // follow a cross-origin redirect.
                if !next.origin().same_origin(&here) && list.has("authorization") {
                    list.remove("authorization");
                    run.note(hop + 1, "cross-origin redirect: the Authorization header is removed");
                }
                // Blink's FindClientHintsToRemove: hints whose permissions
                // policy is 'self' by default leave with a redirect to any
                // origin other than the page's own.
                if !origin.same_origin(&next.origin()) {
                    let gone: Vec<&str> = SELF_HINTS.iter().copied().filter(|h| list.has(h)).collect();
                    if !gone.is_empty() {
                        for h in &gone {
                            list.remove(h);
                        }
                        run.note(hop + 1, format!("redirect to another origin than the page's: Chromium drops client-hint headers {}", gone.join(", ")));
                    }
                }
                if !next.origin().same_origin(&here) && !origin.same_origin(&here) {
                    if !tainted {
                        run.note(hop + 1, "cross-origin redirect after a cross-origin request: the origin is now `null` (tainted)");
                    }
                    tainted = true;
                }
                let new_method = if (matches!(resp.status, 301 | 302) && method == "POST")
                    || (resp.status == 303 && method != "GET" && method != "HEAD")
                {
                    "GET".to_string()
                } else {
                    method.clone()
                };
                if new_method != method {
                    run.note(hop + 1, format!("{} redirect: {} becomes GET, body and Content-Type are dropped", resp.status, method));
                    for h in BODY_HEADERS {
                        list.remove(h);
                    }
                    method = new_method;
                }
                url = next;
                hop += 1;
                continue;
            }
            if cors_flag {
                if let Err((e, hint)) = check_access(&rh, s.credentials, &eff) {
                    run.step(hop, "CORS check on the response", false, e.name());
                    let mut b = run.block(hop, "response", e, &hint, &url_s, None);
                    b.fixes = access_fixes("response", hop, e, &eff.serialize(), s.credentials);
                    break Outcome::Blocked(b);
                }
                run.step(hop, "CORS check on the response", true, "Access-Control-Allow-Origin matches");
            }
            break readable(&mut run, hop, resp, &rh, cors_flag, &url_s);
        };
        if s.credentials == Credentials::Include && cross_origin {
            run.note(0, "credentials 'include': cookies are sent only if the cookie's SameSite and third-party cookie rules allow it");
        }
        for (n, _) in &prepared.headers {
            let l = n.to_ascii_lowercase();
            if headers::chromium_only_safelisted(&l) && cross_origin {
                run.note(0, format!("{n} is CORS-safelisted in Chromium only: Firefox and Safari send a preflight for it"));
            }
        }
        Verdict {
            origin: origin.serialize(),
            request: prepared,
            cross_origin,
            preflight_reasons,
            network: run.network,
            steps: run.steps,
            cache: run.cache,
            outcome,
            notes: run.notes,
        }
    }

    /// The preflight response checks, in Chromium's order. `Ok(Some)` is the
    /// cache entry to store.
    #[allow(clippy::too_many_arguments)]
    fn preflight(
        &self,
        run: &mut Run<'_>,
        hop: usize,
        pre: &Exchange,
        method: &str,
        list: &HeaderList,
        unsafe_h: &[UnsafeHeader],
        eff: &Origin,
        url_s: &str,
    ) -> Result<Option<CacheEntry>, Block> {
        let s = run.s;
        let h = pre.response_headers();
        let include = s.credentials == Credentials::Include;
        if pre.is_redirect() {
            run.step(hop, "preflight: no redirect", false, format!("the OPTIONS request got a {} redirect", pre.status));
            let mut b = run.block(hop, "preflight", CorsError::PreflightDisallowedRedirect, b"", url_s, None);
            b.fixes.push(Fix {
                on: "preflight",
                hop,
                header: "(status)".into(),
                value: "204".into(),
                why: "answer OPTIONS at this URL itself; a preflight may not redirect (or request the final URL directly)".into(),
            });
            return Err(b);
        }
        if let Err((e, hint)) = check_access(&h, s.credentials, eff) {
            let e = e.preflight_variant();
            run.step(hop, "preflight: CORS check", false, e.name());
            let mut b = run.block(hop, "preflight", e, &hint, url_s, None);
            b.fixes = access_fixes("preflight", hop, e, &eff.serialize(), s.credentials);
            return Err(b);
        }
        run.step(hop, "preflight: CORS check", true, "Access-Control-Allow-Origin matches");
        if !(200..=299).contains(&pre.status) {
            run.step(hop, "preflight: ok status", false, format!("status {}", pre.status));
            let mut b = run.block(hop, "preflight", CorsError::PreflightInvalidStatus, b"", url_s, None);
            b.fixes.push(Fix {
                on: "preflight",
                hop,
                header: "(status)".into(),
                value: "204".into(),
                why: "answer OPTIONS with a 2xx status (often a route or auth middleware rejects OPTIONS)".into(),
            });
            return Err(b);
        }
        let methods = match headers::parse_allow_list(h.get("access-control-allow-methods").as_deref(), false) {
            Ok(m) => m,
            Err(bad) => {
                run.step(hop, "preflight: parse Access-Control-Allow-Methods", false, format!("'{}' is not a method token", from_latin1(&bad)));
                let mut b = run.block(hop, "preflight", CorsError::InvalidAllowMethodsPreflightResponse, b"", url_s, None);
                b.fixes.push(Fix {
                    on: "preflight",
                    hop,
                    header: "Access-Control-Allow-Methods".into(),
                    value: method.into(),
                    why: format!("comma-separated method tokens only; '{}' is not one", from_latin1(&bad)),
                });
                return Err(b);
            }
        };
        let allowed_headers = match headers::parse_allow_list(h.get("access-control-allow-headers").as_deref(), true) {
            Ok(m) => m,
            Err(bad) => {
                run.step(hop, "preflight: parse Access-Control-Allow-Headers", false, format!("'{}' is not a header name", from_latin1(&bad)));
                let mut b = run.block(hop, "preflight", CorsError::InvalidAllowHeadersPreflightResponse, b"", url_s, None);
                b.fixes.push(Fix {
                    on: "preflight",
                    hop,
                    header: "Access-Control-Allow-Headers".into(),
                    value: needed_headers(unsafe_h),
                    why: if unsafe_h.is_empty() {
                        format!("'{}' is not a header name, and no request header needs listing: remove the header", from_latin1(&bad))
                    } else {
                        format!("comma-separated header names only; '{}' is not one", from_latin1(&bad))
                    },
                });
                return Err(b);
            }
        };
        let max_age = headers::parse_max_age(h.get("access-control-max-age").as_deref());
        // Method.
        let m_ok = methods.iter().any(|m| m.as_slice() == method.as_bytes())
            || is_safelisted_method(method)
            || (!include && methods.iter().any(|m| m.as_slice() == b"*"));
        if !m_ok {
            run.step(hop, "preflight: method allowed", false, format!("{method} not in Access-Control-Allow-Methods"));
            let mut b = run.block(hop, "preflight", CorsError::MethodDisallowedByPreflightResponse, method.as_bytes(), url_s, None);
            let mut why = String::from("list the method exactly as sent (methods compare case-sensitively)");
            if method.bytes().any(|c| c.is_ascii_lowercase()) {
                why = format!(
                    "fetch() upper-cases only DELETE, GET, HEAD, OPTIONS, POST and PUT; '{method}' goes out as written and must be listed as written (or send '{}' from the page)",
                    method.to_ascii_uppercase()
                );
            } else if include && methods.iter().any(|m| m.as_slice() == b"*") {
                why = "`*` is a literal method name when credentials are included: list the method".into();
            }
            b.fixes.push(Fix { on: "preflight", hop, header: "Access-Control-Allow-Methods".into(), value: method.into(), why });
            return Err(b);
        }
        run.step(hop, "preflight: method allowed", true, method.to_string());
        // Headers.
        let wildcard = !include && allowed_headers.iter().any(|x| x.as_slice() == b"*");
        if !wildcard {
            let missing: Vec<String> =
                unsafe_h.iter().filter(|u| !allowed_headers.iter().any(|a| a.as_slice() == u.name.as_bytes())).map(|u| u.name.clone()).collect();
            if !missing.is_empty() {
                let mut sorted = missing.clone();
                sorted.sort();
                sorted.dedup();
                run.step(hop, "preflight: headers allowed", false, format!("not in Access-Control-Allow-Headers: {}", sorted.join(", ")));
                let mut b = run.block(hop, "preflight", CorsError::HeaderDisallowedByPreflightResponse, sorted[0].as_bytes(), url_s, None);
                b.disallowed_headers = sorted.clone();
                let why = if include && allowed_headers.iter().any(|x| x.as_slice() == b"*") {
                    "`*` is a literal header name when credentials are included: list every header".to_string()
                } else {
                    "every request header that is not CORS-safelisted must be listed (case-insensitive)".to_string()
                };
                b.fixes.push(Fix { on: "preflight", hop, header: "Access-Control-Allow-Headers".into(), value: needed_headers(unsafe_h), why });
                return Err(b);
            }
        } else if list.has("authorization") && !allowed_headers.iter().any(|x| x.as_slice() == b"authorization") {
            run.note(
                hop,
                "`Access-Control-Allow-Headers: *` lets Authorization through in Chromium 158 (CorsNonWildcardRequestHeadersSupport is off); the Fetch standard and Firefox require listing `Authorization` explicitly",
            );
        }
        run.step(hop, "preflight: headers allowed", true, if wildcard {
                "`*`".to_string()
            } else if unsafe_h.is_empty() {
                "none needed".to_string()
            } else {
                needed_headers(unsafe_h)
            });
        run.cache.push(CacheInfo { hop, max_age });
        if max_age.seconds == 0 {
            return Ok(None);
        }
        Ok(Some(CacheEntry { origin: eff.serialize(), url: url_s.into(), credentials: include, methods, headers: allowed_headers }))
    }
}

fn userinfo(u: &Url) -> String {
    if u.password.is_empty() { u.username.clone() } else { format!("{}:{}", u.username, u.password) }
}

/// Sorted, de-duplicated names for `Access-Control-Allow-Headers`; empty when
/// no request header needs listing (a [`Fix`] with an empty value means
/// "remove the header").
fn needed_headers(unsafe_h: &[UnsafeHeader]) -> String {
    let mut n: Vec<&str> = unsafe_h.iter().map(|u| u.name.as_str()).collect();
    n.sort();
    n.dedup();
    n.join(", ")
}

/// Every header of a preflight response that keeps it from passing, checked
/// independently (the block itself names only the first failing check).
fn preflight_fixes(hop: usize, pre: &Exchange, method: &str, unsafe_h: &[UnsafeHeader], eff: &Origin, credentials: Credentials) -> Vec<Fix> {
    let h = pre.response_headers();
    let include = credentials == Credentials::Include;
    let mut out = Vec::new();
    if pre.is_redirect() || !(200..=299).contains(&pre.status) {
        out.push(Fix { on: "preflight", hop, header: "(status)".into(), value: "204".into(), why: "a 2xx status, without redirecting".into() });
    }
    if let Err((e, _)) = check_access(&h, credentials, eff) {
        out.extend(access_fixes("preflight", hop, e, &eff.serialize(), credentials));
    }
    if !is_safelisted_method(method) {
        let ok = match headers::parse_allow_list(h.get("access-control-allow-methods").as_deref(), false) {
            Ok(m) => m.iter().any(|m| m.as_slice() == method.as_bytes()) || (!include && m.iter().any(|m| m.as_slice() == b"*")),
            Err(_) => false,
        };
        if !ok {
            out.push(Fix {
                on: "preflight",
                hop,
                header: "Access-Control-Allow-Methods".into(),
                value: method.into(),
                why: "list the method exactly as sent".into(),
            });
        }
    } else if headers::parse_allow_list(h.get("access-control-allow-methods").as_deref(), false).is_err() {
        out.push(Fix {
            on: "preflight",
            hop,
            header: "Access-Control-Allow-Methods".into(),
            value: String::new(),
            why: "an unparsable value fails the preflight even for GET, HEAD and POST: remove it or send method tokens".into(),
        });
    }
    let needed = needed_headers(unsafe_h);
    let ok = match headers::parse_allow_list(h.get("access-control-allow-headers").as_deref(), true) {
        Ok(a) => (!include && a.iter().any(|x| x.as_slice() == b"*")) || unsafe_h.iter().all(|u| a.iter().any(|x| x.as_slice() == u.name.as_bytes())),
        Err(_) => false,
    };
    if !ok {
        let why = if needed.is_empty() {
            "no request header needs it, and an unparsable value fails the preflight: remove it"
        } else {
            "every request header that is not CORS-safelisted, comma-separated"
        };
        out.push(Fix { on: "preflight", hop, header: "Access-Control-Allow-Headers".into(), value: needed, why: why.into() });
    }
    out
}

fn readable(run: &mut Run<'_>, hop: usize, resp: &Exchange, rh: &ResponseHeaders, cors: bool, url_s: &str) -> Outcome {
    let s = run.s;
    let names = rh.names();
    let forbidden = |n: &str| n == "set-cookie" || n == "set-cookie2";
    let mut exposed = Vec::new();
    let mut hidden = Vec::new();
    let expose = headers::parse_expose_list(rh.get("access-control-expose-headers").as_deref());
    if cors && expose.is_err() {
        run.note(hop, "Access-Control-Expose-Headers does not parse (names separated by commas only): it exposes nothing");
    }
    let list = expose.unwrap_or_default();
    let star = list.iter().any(|x| x == "*") && s.credentials != Credentials::Include;
    if cors && s.credentials == Credentials::Include && list.iter().any(|x| x == "*") {
        run.note(hop, "Access-Control-Expose-Headers: `*` is a literal name when credentials are included");
    }
    for n in names {
        let ok = !forbidden(&n) && (!cors || star || headers::SAFELISTED_RESPONSE.contains(&n.as_str()) || list.contains(&n));
        if ok { exposed.push(n) } else { hidden.push(n) }
    }
    let mut unreadable = Vec::new();
    let mut fixes = Vec::new();
    for r in &s.read {
        let l = r.to_ascii_lowercase();
        if !exposed.contains(&l) {
            unreadable.push(l.clone());
        }
    }
    if !unreadable.is_empty() {
        let (settable, never): (Vec<String>, Vec<String>) = unreadable.iter().cloned().partition(|n| !forbidden(n));
        if !settable.is_empty() {
            let mut v = list.clone();
            v.retain(|x| x != "*");
            for n in &settable {
                if !v.contains(n) {
                    v.push(n.clone());
                }
            }
            fixes.push(Fix {
                on: "response",
                hop,
                header: "Access-Control-Expose-Headers".into(),
                value: v.join(", "),
                why: "response headers other than the 7 safelisted ones are readable only when listed".into(),
            });
        }
        if !never.is_empty() {
            run.note(hop, "Set-Cookie and Set-Cookie2 are never readable from JavaScript, whatever the server sends");
        }
    }
    run.step(hop, "response readable", true, format!("status {}", resp.status));
    Outcome::Readable { hop, status: resp.status, url: url_s.into(), cors, exposed, hidden, unreadable, fixes }
}

/// The response headers a server needs to send so this request succeeds: for
/// the preflight (if one is needed) and for the response.
pub fn requirements(s: &Scenario) -> Result<(Vec<Fix>, Verdict), String> {
    let mut probe = s.clone();
    probe.hops = vec![Hop { preflight: None, response: None }];
    let mut v = evaluate(&probe);
    if let Outcome::InvalidRequest(e) = &v.outcome {
        return Err(e.clone());
    }
    // Local Network Access is decided before anything is sent: keep its page
    // fix and look at the rest as if the user allowed it.
    let mut page_fixes = Vec::new();
    if let Outcome::Blocked(b) = &v.outcome {
        page_fixes.extend(b.fixes.iter().filter(|f| f.on == "page").cloned());
        if b.error == CorsError::LocalNetworkAccessPermissionDenied {
            probe.local_network = Permission::Granted;
            v = evaluate(&probe);
        }
    }
    let origin = Origin::parse(&s.origin).map_err(|e| e.to_string())?.serialize();
    let include = s.credentials == Credentials::Include;
    let mut out = page_fixes;
    if !v.cross_origin {
        return Ok((out, v));
    }
    let push = |out: &mut Vec<Fix>, on: &'static str, h: &str, val: &str, why: &str| {
        out.push(Fix { on, hop: 0, header: h.into(), value: val.into(), why: why.into() })
    };
    if !v.preflight_reasons.is_empty() {
        push(&mut out, "preflight", "(status)", "204", "any 2xx, without redirecting");
        push(&mut out, "preflight", "Access-Control-Allow-Origin", &origin, "the exact origin");
        if include {
            push(&mut out, "preflight", "Access-Control-Allow-Credentials", "true", "credentials are included");
        }
        let method = &v.request.method;
        if !is_safelisted_method(method) {
            push(&mut out, "preflight", "Access-Control-Allow-Methods", method, "case-sensitive");
        }
        let names: Vec<UnsafeHeader> =
            v.preflight_reasons.iter().filter_map(|r| if let PreflightReason::Header(h) = r { Some(h.clone()) } else { None }).collect();
        if !names.is_empty() {
            push(&mut out, "preflight", "Access-Control-Allow-Headers", &needed_headers(&names), "every non-safelisted request header");
        }
        push(&mut out, "preflight", "Access-Control-Max-Age", "600", "optional: cache the preflight (Chromium caps at 7200 s)");
        push(&mut out, "preflight", "Vary", "Origin", "when the value is echoed per origin");
    }
    push(&mut out, "response", "Access-Control-Allow-Origin", &origin, "the exact origin (or `*` without credentials)");
    if include {
        push(&mut out, "response", "Access-Control-Allow-Credentials", "true", "credentials are included");
    }
    let mut read: Vec<String> = s.read.iter().map(|r| r.to_ascii_lowercase()).filter(|r| !headers::SAFELISTED_RESPONSE.contains(&r.as_str())).collect();
    read.dedup();
    if !read.is_empty() {
        push(&mut out, "response", "Access-Control-Expose-Headers", &read.join(", "), "headers the page reads");
    }
    push(&mut out, "response", "Vary", "Origin", "when the value is echoed per origin");
    Ok((out, v))
}

impl UnsafeReason {
    pub fn describe(self) -> &'static str {
        match self {
            UnsafeReason::Name => "not a CORS-safelisted header",
            UnsafeReason::TooLong => "safelisted name, but the value is longer than 128 bytes",
            UnsafeReason::Value => "safelisted name, but this value is not allowed",
            UnsafeReason::Budget => "the safelisted header values add up to more than 1024 bytes",
        }
    }
}
