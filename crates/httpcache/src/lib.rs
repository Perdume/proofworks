//! # httpcache
//!
//! What an HTTP cache does with a response, decided from the request and
//! response headers alone, rule by rule as
//! [RFC 9111](https://www.rfc-editor.org/rfc/rfc9111) defines it:
//!
//! 1. may a **shared** cache (CDN, proxy) or a **private** cache (browser)
//!    **store** it (§3: method, status, `no-store`, `private`,
//!    `Authorization`, explicit or heuristic freshness);
//! 2. its **freshness lifetime** (§4.2.1: `s-maxage` > `max-age` > `Expires`
//!    − `Date`, else the 10 % heuristic on `Last-Modified`, §4.2.2) and its
//!    **age** (§4.2.3: `Age`, `Date`, request and response times);
//! 3. for a later request, whether the cache **reuses** it as is, serves it
//!    stale (`max-stale`, `stale-while-revalidate`), must **revalidate** it
//!    (and with which `If-None-Match` / `If-Modified-Since`), or must forward
//!    the request (`Vary` mismatch, a method that is not safe).
//!
//! Every decision comes with the RFC clause behind it. Besides the RFC
//! reading ([`Model::Rfc9111`]), the npm library `http-cache-semantics`
//! 4.3.0 (used by `got`, `cacheable-request`, npm's `make-fetch-happen`) is
//! modelled exactly, as the RFC plus a list of named [`Quirk`]s, and checked
//! against the library itself on thousands of generated cases. Chromium's
//! HTTP cache is compared with the RFC reading on representative cases.
//!
//! ```
//! use httpcache::{evaluate, CacheKind, Model, Outcome, Scenario};
//!
//! let mut s = Scenario::new(CacheKind::Shared);
//! s.response.headers.push(("Cache-Control".into(), "max-age=60, must-revalidate".into()));
//! s.response.headers.push(("ETag".into(), "\"v1\"".into()));
//! s.next_after(30);
//! let v = evaluate(&s, Model::Rfc9111.profile());
//! assert!(v.storable);
//! assert_eq!(v.lifetime, 60.0);
//! assert_eq!(v.reuse.as_ref().unwrap().outcome, Outcome::Fresh);
//!
//! // http-cache-semantics 4.3.0 revalidates a fresh must-revalidate response.
//! let lib = evaluate(&s, Model::HttpCacheSemantics.profile());
//! let r = lib.reuse.unwrap();
//! assert_eq!(r.outcome, Outcome::Validate);
//! assert_eq!(r.if_none_match.as_deref(), Some("\"v1\""));
//! ```
#![no_std]
#![forbid(unsafe_code)]

extern crate alloc;
#[cfg(feature = "std")]
extern crate std;

pub mod cc;
pub mod date;
pub mod js;
pub mod json;
pub mod lint;
mod scenario_json;

use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

pub use cc::Directives;
pub use lint::{Finding, Severity};
pub use scenario_json::{scenario_from_json, verdict_to_json};

/// A header list in order; names are matched case-insensitively.
pub type Headers = Vec<(String, String)>;

/// Which kind of cache stores the response.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CacheKind {
    /// A cache shared by many users: CDN, reverse proxy, forward proxy.
    Shared,
    /// A cache for one user: the browser's HTTP cache, an HTTP client's cache.
    Private,
}

impl CacheKind {
    pub fn name(self) -> &'static str {
        match self {
            CacheKind::Shared => "shared",
            CacheKind::Private => "private",
        }
    }
    pub fn parse(s: &str) -> Option<CacheKind> {
        match s {
            "shared" => Some(CacheKind::Shared),
            "private" => Some(CacheKind::Private),
            _ => None,
        }
    }
}

/// A request: method, target URI (optional) and header fields.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Request {
    pub method: String,
    pub url: Option<String>,
    pub headers: Headers,
}

impl Default for Request {
    fn default() -> Self {
        Request { method: "GET".into(), url: None, headers: Vec::new() }
    }
}

/// A response: status code and header fields.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Response {
    pub status: u16,
    pub headers: Headers,
}

impl Default for Response {
    fn default() -> Self {
        Response { status: 200, headers: Vec::new() }
    }
}

/// One exchange that reached the cache, and optionally a later request for
/// the same URI. Times are Unix seconds on the cache's clock.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Scenario {
    pub cache: CacheKind,
    /// The request that fetched the response.
    pub request: Request,
    pub response: Response,
    /// When the cache sent `request` (RFC 9111 §4.2.3 `request_time`).
    pub request_time: i64,
    /// When the response arrived (`response_time`).
    pub response_time: i64,
    /// The moment the verdict describes (`now`): the time of `next`, or of
    /// the age and freshness report.
    pub now: i64,
    /// A later request the stored response might satisfy.
    pub next: Option<Request>,
    /// The origin's answer to the revalidation sent at `now` (a 304, or a
    /// full response), to see how the stored response is updated (§4.3.3,
    /// §4.3.4, §3.2).
    pub validation: Option<Response>,
}

/// The time every scenario starts at unless told otherwise: 2026-01-01T00:00:00Z.
pub const EPOCH: i64 = 1_767_225_600;

impl Scenario {
    /// A `GET` answered `200` with no header fields, received at [`EPOCH`].
    pub fn new(cache: CacheKind) -> Scenario {
        Scenario {
            cache,
            request: Request::default(),
            response: Response::default(),
            request_time: EPOCH,
            response_time: EPOCH,
            now: EPOCH,
            next: None,
            validation: None,
        }
    }

    /// Asks about the same request again, `secs` seconds after the response
    /// arrived.
    pub fn next_after(&mut self, secs: i64) {
        self.now = self.response_time + secs;
        self.next = Some(self.request.clone());
    }
}

/// A named departure from RFC 9111 that a real implementation makes. A
/// [`Profile`] is a set of them; the empty set is the RFC.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Quirk {
    /// Age is `Age` plus resident time; `Date` and the response delay are
    /// ignored (RFC 9111 §4.2.3 takes the larger of apparent and corrected age).
    AgeIgnoresDate,
    /// `must-revalidate` forces revalidation even while fresh (§5.2.2.2:
    /// only once stale).
    MustRevalidateWhileFresh,
    /// `no-cache` sets the freshness lifetime to 0 instead of requiring
    /// validation on every reuse (§5.2.2.4, §4).
    NoCacheIsZeroLifetime,
    /// `max-stale`, `stale-while-revalidate` and `stale-if-error` serve stale
    /// responses that `no-cache`, `must-revalidate`, `proxy-revalidate` or
    /// `s-maxage` forbid serving stale (§4.2.4).
    StaleDespiteProhibition,
    /// A stored response only satisfies a request with the same method: a
    /// stored GET does not answer HEAD (RFC 9110 §9.3.2) and a stored POST
    /// answers POST instead of GET (RFC 9110 §9.3.3).
    SameMethodOnly,
    /// A request with a method that is not safe (POST, PUT, DELETE, …) is
    /// matched against stored responses like a safe one (RFC 9111 §4: such
    /// requests are written through).
    NonSafeFromCache,
    /// A response `Pragma: no-cache` (without `Cache-Control`) acts as
    /// `no-cache` (RFC 9111 §5.4: undefined in responses).
    ResponsePragma,
    /// A request `Pragma: no-cache` counts even when the request has
    /// `Cache-Control` (RFC 7234 §5.4: only without it).
    RequestPragmaAlways,
    /// A shared cache gives a response with `Set-Cookie` (and neither
    /// `public` nor `immutable`) a lifetime of 0 (RFC 9111 §7.3: Set-Cookie
    /// does not inhibit caching).
    SetCookieZeroInShared,
    /// A shared cache gives a `proxy-revalidate` response a lifetime of 0
    /// (§5.2.2.8: revalidate once stale).
    ProxyRevalidateZero,
    /// `immutable` raises an `Expires`, heuristic or missing lifetime to at
    /// least 86,400,000 seconds (the library's 24 h default is in
    /// milliseconds but compared with seconds; RFC 8246 does not change
    /// freshness at all).
    ImmutableMinTtl,
    /// `Vary: *` (exactly) sets the lifetime to 0 (§4.1: it only never
    /// matches).
    VaryStarZeroLifetime,
    /// Only 200, 203, 204, 300–303, 307, 308, 404, 405, 410, 414 and 501 are
    /// storable, even with explicit freshness (§3: any final status).
    UnderstoodStatusesOnly,
    /// `private` does not make a response storable in a private cache
    /// (§3, §5.2.2.7).
    PrivateNotACacheableMark,
    /// `max-stale=N` needs staleness strictly below N (§5.2.1.2: "no more
    /// than").
    MaxStaleExclusive,
    /// `Vary` compares request field values byte for byte (§4.1 allows
    /// white space and line-combining normalisation).
    VaryExactBytes,
    /// Revalidating a stored non-GET response, or a request with `If-Match`,
    /// `If-Unmodified-Since` or `Accept-Ranges`, drops `If-Modified-Since` and
    /// weak entity tags (§4.3.1: the entity tags MUST be sent; If-None-Match
    /// uses weak comparison, RFC 9110 §13.1.2).
    WeakValidatorsDropped,
    /// POST responses are storable without a `Content-Location` naming the
    /// request URI (RFC 9110 §9.3.3).
    PostWithoutContentLocation,
    /// `must-understand` is ignored, so `no-store` always wins (§5.2.2.3).
    MustUnderstandIgnored,
    /// `only-if-cached` is ignored (§5.2.1.7: 504 instead of contacting
    /// the origin).
    OnlyIfCachedIgnored,
    /// Cache-Control read with `split(",")` / `split("=", 2)`: names
    /// case-sensitive (§5.2), commas inside quoted arguments split, the last
    /// repeat wins (§4.2.1: the first), `directive=` (empty) is ignored;
    /// `Pragma` matched as a substring.
    NaiveDirectives,
    /// Numbers read with JavaScript `parseInt`: `60abc` is 60, negatives
    /// pass, no 2^31 cap, invalid is 0 (§1.2.2, §4.2.1: invalid → stale).
    LenientNumbers,
    /// Dates read with V8 `Date.parse`: any zone, ISO 8601, `0` is the year
    /// 2000, 31 Feb rolls over, two-digit years pivot at 50 (§4.2, RFC 9110
    /// §5.6.7).
    V8Dates,
    /// A header field with an empty value counts as absent (`Expires: ` is
    /// "no Expires", not "already expired", §5.3).
    EmptyFieldAbsent,
    /// A 304 only updates header fields the stored response already has; new
    /// ones (a `Cache-Control` the original lacked) are dropped (§3.2: add
    /// each header field).
    MergeOnlyExistingFields,
    /// A 304 with a strong ETag updates a stored response whose ETag is the
    /// weak form of it (§4.3.4: strong validators select only the same
    /// strong validator).
    StrongMatchesWeakStored,
    /// A 304 without `Date` leaves the stored `Date` in place, so the updated
    /// response looks as old as the original (RFC 9110 §6.6.1: record the
    /// receipt time as `Date`).
    NoDateAdded,
    /// The stored `Age` survives a successful validation, so the updated
    /// response starts old (§4.2: age counts from generation or validation).
    KeepsStoredAge,
    /// `no-cache="field, ..."` acts as plain `no-cache` (§5.2.2.4: the
    /// response may be reused; only the listed fields need revalidation).
    QualifiedNoCacheAsUnqualified,
    /// `private="field, ..."` keeps the whole response out of a shared cache
    /// (§5.2.2.7: only the listed fields must not be stored).
    QualifiedPrivateAsUnqualified,
}

/// Every quirk, in declaration order.
pub const QUIRKS: [Quirk; 30] = [
    Quirk::AgeIgnoresDate,
    Quirk::MustRevalidateWhileFresh,
    Quirk::NoCacheIsZeroLifetime,
    Quirk::StaleDespiteProhibition,
    Quirk::SameMethodOnly,
    Quirk::NonSafeFromCache,
    Quirk::ResponsePragma,
    Quirk::RequestPragmaAlways,
    Quirk::SetCookieZeroInShared,
    Quirk::ProxyRevalidateZero,
    Quirk::ImmutableMinTtl,
    Quirk::VaryStarZeroLifetime,
    Quirk::UnderstoodStatusesOnly,
    Quirk::PrivateNotACacheableMark,
    Quirk::MaxStaleExclusive,
    Quirk::VaryExactBytes,
    Quirk::WeakValidatorsDropped,
    Quirk::PostWithoutContentLocation,
    Quirk::MustUnderstandIgnored,
    Quirk::OnlyIfCachedIgnored,
    Quirk::NaiveDirectives,
    Quirk::LenientNumbers,
    Quirk::V8Dates,
    Quirk::EmptyFieldAbsent,
    Quirk::MergeOnlyExistingFields,
    Quirk::StrongMatchesWeakStored,
    Quirk::NoDateAdded,
    Quirk::KeepsStoredAge,
    Quirk::QualifiedNoCacheAsUnqualified,
    Quirk::QualifiedPrivateAsUnqualified,
];

impl Quirk {
    /// A stable kebab-case identifier.
    pub fn id(self) -> &'static str {
        match self {
            Quirk::AgeIgnoresDate => "age-ignores-date",
            Quirk::MustRevalidateWhileFresh => "must-revalidate-while-fresh",
            Quirk::NoCacheIsZeroLifetime => "no-cache-is-zero-lifetime",
            Quirk::StaleDespiteProhibition => "stale-despite-prohibition",
            Quirk::SameMethodOnly => "same-method-only",
            Quirk::NonSafeFromCache => "non-safe-from-cache",
            Quirk::ResponsePragma => "response-pragma",
            Quirk::RequestPragmaAlways => "request-pragma-always",
            Quirk::SetCookieZeroInShared => "set-cookie-zero-in-shared",
            Quirk::ProxyRevalidateZero => "proxy-revalidate-zero",
            Quirk::ImmutableMinTtl => "immutable-min-ttl",
            Quirk::VaryStarZeroLifetime => "vary-star-zero-lifetime",
            Quirk::UnderstoodStatusesOnly => "understood-statuses-only",
            Quirk::PrivateNotACacheableMark => "private-not-a-cacheable-mark",
            Quirk::MaxStaleExclusive => "max-stale-exclusive",
            Quirk::VaryExactBytes => "vary-exact-bytes",
            Quirk::WeakValidatorsDropped => "weak-validators-dropped",
            Quirk::PostWithoutContentLocation => "post-without-content-location",
            Quirk::MustUnderstandIgnored => "must-understand-ignored",
            Quirk::OnlyIfCachedIgnored => "only-if-cached-ignored",
            Quirk::NaiveDirectives => "naive-directives",
            Quirk::LenientNumbers => "lenient-numbers",
            Quirk::V8Dates => "v8-dates",
            Quirk::EmptyFieldAbsent => "empty-field-absent",
            Quirk::MergeOnlyExistingFields => "merge-only-existing-fields",
            Quirk::StrongMatchesWeakStored => "strong-matches-weak-stored",
            Quirk::NoDateAdded => "no-date-added",
            Quirk::KeepsStoredAge => "keeps-stored-age",
            Quirk::QualifiedNoCacheAsUnqualified => "qualified-no-cache-as-unqualified",
            Quirk::QualifiedPrivateAsUnqualified => "qualified-private-as-unqualified",
        }
    }

    /// The RFC clause the quirk departs from.
    pub fn clause(self) -> &'static str {
        match self {
            Quirk::AgeIgnoresDate => "RFC 9111 §4.2.3",
            Quirk::MustRevalidateWhileFresh => "RFC 9111 §5.2.2.2",
            Quirk::NoCacheIsZeroLifetime => "RFC 9111 §5.2.2.4",
            Quirk::StaleDespiteProhibition => "RFC 9111 §4.2.4",
            Quirk::SameMethodOnly => "RFC 9110 §9.3.2, §9.3.3",
            Quirk::NonSafeFromCache => "RFC 9111 §4",
            Quirk::ResponsePragma => "RFC 9111 §5.4",
            Quirk::RequestPragmaAlways => "RFC 7234 §5.4",
            Quirk::SetCookieZeroInShared => "RFC 9111 §7.3",
            Quirk::ProxyRevalidateZero => "RFC 9111 §5.2.2.8",
            Quirk::ImmutableMinTtl => "RFC 8246 §2",
            Quirk::VaryStarZeroLifetime => "RFC 9111 §4.1",
            Quirk::UnderstoodStatusesOnly => "RFC 9111 §3",
            Quirk::PrivateNotACacheableMark => "RFC 9111 §3, §5.2.2.7",
            Quirk::MaxStaleExclusive => "RFC 9111 §5.2.1.2",
            Quirk::VaryExactBytes => "RFC 9111 §4.1",
            Quirk::WeakValidatorsDropped => "RFC 9111 §4.3.1",
            Quirk::PostWithoutContentLocation => "RFC 9110 §9.3.3",
            Quirk::MustUnderstandIgnored => "RFC 9111 §5.2.2.3",
            Quirk::OnlyIfCachedIgnored => "RFC 9111 §5.2.1.7",
            Quirk::NaiveDirectives => "RFC 9111 §5.2, §4.2.1",
            Quirk::LenientNumbers => "RFC 9111 §1.2.2, §4.2.1",
            Quirk::V8Dates => "RFC 9111 §4.2, RFC 9110 §5.6.7",
            Quirk::EmptyFieldAbsent => "RFC 9111 §5.3",
            Quirk::MergeOnlyExistingFields => "RFC 9111 §3.2",
            Quirk::StrongMatchesWeakStored => "RFC 9111 §4.3.4",
            Quirk::NoDateAdded => "RFC 9110 §6.6.1",
            Quirk::KeepsStoredAge => "RFC 9111 §4.2, §4.2.3",
            Quirk::QualifiedNoCacheAsUnqualified => "RFC 9111 §5.2.2.4",
            Quirk::QualifiedPrivateAsUnqualified => "RFC 9111 §5.2.2.7",
        }
    }

    pub fn parse(id: &str) -> Option<Quirk> {
        QUIRKS.iter().copied().find(|q| q.id() == id)
    }

    fn bit(self) -> u32 {
        1 << (self as u32)
    }
}

/// A set of [`Quirk`]s on top of RFC 9111.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Profile(u32);

impl Profile {
    /// RFC 9111 as written (no quirks).
    pub const RFC9111: Profile = Profile(0);

    pub fn has(self, q: Quirk) -> bool {
        self.0 & q.bit() != 0
    }
    pub fn with(self, q: Quirk) -> Profile {
        Profile(self.0 | q.bit())
    }
    pub fn without(self, q: Quirk) -> Profile {
        Profile(self.0 & !q.bit())
    }
    pub fn quirks(self) -> impl Iterator<Item = Quirk> {
        QUIRKS.into_iter().filter(move |q| self.has(*q))
    }
    fn of(qs: &[Quirk]) -> Profile {
        qs.iter().fold(Profile::RFC9111, |p, q| p.with(*q))
    }
}

/// The implementations this crate models.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Model {
    /// RFC 9111 (with RFC 5861 `stale-while-revalidate` / `stale-if-error`).
    Rfc9111,
    /// npm `http-cache-semantics` 4.3.0.
    HttpCacheSemantics,
}

pub const MODELS: [Model; 2] = [Model::Rfc9111, Model::HttpCacheSemantics];

impl Model {
    pub fn name(self) -> &'static str {
        match self {
            Model::Rfc9111 => "rfc9111",
            Model::HttpCacheSemantics => "http-cache-semantics",
        }
    }
    pub fn parse(s: &str) -> Option<Model> {
        MODELS.iter().copied().find(|m| m.name() == s || (s == "rfc" && *m == Model::Rfc9111) || (s == "hcs" && *m == Model::HttpCacheSemantics))
    }
    pub fn profile(self) -> Profile {
        match self {
            Model::Rfc9111 => Profile::RFC9111,
            Model::HttpCacheSemantics => Profile::of(&[
                Quirk::AgeIgnoresDate,
                Quirk::MustRevalidateWhileFresh,
                Quirk::NoCacheIsZeroLifetime,
                Quirk::StaleDespiteProhibition,
                Quirk::SameMethodOnly,
                Quirk::NonSafeFromCache,
                Quirk::ResponsePragma,
                Quirk::RequestPragmaAlways,
                Quirk::SetCookieZeroInShared,
                Quirk::ProxyRevalidateZero,
                Quirk::ImmutableMinTtl,
                Quirk::VaryStarZeroLifetime,
                Quirk::UnderstoodStatusesOnly,
                Quirk::PrivateNotACacheableMark,
                Quirk::MaxStaleExclusive,
                Quirk::VaryExactBytes,
                Quirk::WeakValidatorsDropped,
                Quirk::PostWithoutContentLocation,
                Quirk::MustUnderstandIgnored,
                Quirk::OnlyIfCachedIgnored,
                Quirk::NaiveDirectives,
                Quirk::LenientNumbers,
                Quirk::V8Dates,
                Quirk::EmptyFieldAbsent,
                Quirk::MergeOnlyExistingFields,
                Quirk::StrongMatchesWeakStored,
                Quirk::NoDateAdded,
                Quirk::KeepsStoredAge,
                Quirk::QualifiedNoCacheAsUnqualified,
                Quirk::QualifiedPrivateAsUnqualified,
            ]),
        }
    }
}

/// One rule that took part in a decision.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Step {
    /// Kebab-case rule name, e.g. `no-store`, `vary-mismatch`.
    pub rule: &'static str,
    /// Where the rule comes from, e.g. `RFC 9111 §5.2.2.5`.
    pub clause: &'static str,
    pub text: String,
}

fn step(rule: &'static str, clause: &'static str, text: impl Into<String>) -> Step {
    Step { rule, clause, text: text.into() }
}

/// Where the freshness lifetime came from.
#[derive(Clone, Debug, PartialEq)]
pub enum Source {
    /// `s-maxage` (shared caches).
    SMaxAge,
    /// `max-age`.
    MaxAge,
    /// `Expires` minus `Date`.
    Expires,
    /// A fraction (10 %) of `Date` minus `Last-Modified`.
    Heuristic,
    /// No explicit freshness and no usable `Last-Modified`.
    None,
    /// Forced to a value by a rule (invalid field, a quirk); the step says which.
    Forced,
}

impl Source {
    pub fn name(&self) -> &'static str {
        match self {
            Source::SMaxAge => "s-maxage",
            Source::MaxAge => "max-age",
            Source::Expires => "expires",
            Source::Heuristic => "heuristic",
            Source::None => "none",
            Source::Forced => "forced",
        }
    }
}

/// RFC 9111 §4.2.3, in seconds.
#[derive(Clone, Debug, PartialEq)]
pub struct Age {
    /// `Age` field value (0 if absent or invalid).
    pub age_value: f64,
    /// `max(0, response_time - date_value)` (0 without a valid `Date`).
    pub apparent_age: f64,
    /// `age_value + (response_time - request_time)`.
    pub corrected_age_value: f64,
    pub corrected_initial_age: f64,
    /// `now - response_time`.
    pub resident_time: f64,
    pub current_age: f64,
}

/// What the cache does with the later request.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    /// Served from the cache: the stored response is fresh.
    Fresh,
    /// Served stale from the cache because the request allows it (`max-stale`).
    Stale,
    /// Served stale now, revalidated in the background (`stale-while-revalidate`).
    StaleWhileRevalidate,
    /// The request goes to the origin as a conditional request (validators
    /// below); a 304 lets the cache reuse the stored response.
    Validate,
    /// The stored response cannot be used for this request; the request goes
    /// to the origin unchanged.
    Forward,
    /// A method that is not safe: forwarded, and a non-error response invalidates the
    /// stored response (§4, §4.4).
    WriteThrough,
    /// `only-if-cached` and the cache cannot answer: 504 (§5.2.1.7).
    GatewayTimeout,
}

impl Outcome {
    pub fn name(self) -> &'static str {
        match self {
            Outcome::Fresh => "fresh",
            Outcome::Stale => "stale",
            Outcome::StaleWhileRevalidate => "stale-while-revalidate",
            Outcome::Validate => "validate",
            Outcome::Forward => "forward",
            Outcome::WriteThrough => "write-through",
            Outcome::GatewayTimeout => "gateway-timeout",
        }
    }
    /// Whether the client gets the stored response (now).
    pub fn served_from_cache(self) -> bool {
        matches!(self, Outcome::Fresh | Outcome::Stale | Outcome::StaleWhileRevalidate)
    }
}

/// The verdict for the later request.
#[derive(Clone, Debug, PartialEq)]
pub struct Reuse {
    pub outcome: Outcome,
    pub steps: Vec<Step>,
    /// `If-None-Match` of the request the cache sends to the origin
    /// (`Validate`, `StaleWhileRevalidate`).
    pub if_none_match: Option<String>,
    /// `If-Modified-Since` of that request.
    pub if_modified_since: Option<String>,
}

/// Everything the cache decides about one scenario.
#[derive(Clone, Debug, PartialEq)]
pub struct Verdict {
    pub cache: CacheKind,
    pub profile: Profile,
    pub storable: bool,
    /// Why the response may or may not be stored (the failing rules when not).
    pub store: Vec<Step>,
    /// Freshness lifetime in seconds (0 when not storable).
    pub lifetime: f64,
    pub source: Source,
    /// How the lifetime was reached.
    pub freshness: Vec<Step>,
    pub age: Age,
    /// `lifetime > current_age` at `now`.
    pub fresh: bool,
    /// How long from `now` the cache may answer without the origin, fresh or
    /// stale by permission (`stale-while-revalidate`, `stale-if-error`), in
    /// milliseconds. `http-cache-semantics` calls this `timeToLive()`.
    pub ttl_ms: f64,
    /// The later request, if the scenario has one and the response is storable.
    pub reuse: Option<Reuse>,
    /// Header fields (lower-case) the cache must leave out: listed by
    /// `no-cache="..."` (not sent without revalidation, §5.2.2.4) or, in a
    /// shared cache, by `private="..."` (not stored, §5.2.2.7).
    pub withheld: Vec<String>,
    /// What the scenario's `validation` response does to the stored response.
    pub revalidated: Option<alloc::boxed::Box<Revalidated>>,
    /// Header advice (see [`lint`]); RFC reading only.
    pub findings: Vec<Finding>,
}

/// Header access under a profile.
struct Fields<'a> {
    h: &'a Headers,
    p: Profile,
}

impl Fields<'_> {
    /// All lines of `name` combined with ", " (RFC 9110 §5.3); `None` if absent
    /// (or empty, under [`Quirk::EmptyFieldAbsent`]).
    fn get(&self, name: &str) -> Option<String> {
        let mut out: Option<String> = None;
        for (k, v) in self.h {
            if k.eq_ignore_ascii_case(name) {
                let v = v.trim_matches([' ', '\t']);
                match &mut out {
                    None => out = Some(v.to_string()),
                    Some(o) => {
                        o.push_str(", ");
                        o.push_str(v);
                    }
                }
            }
        }
        if self.p.has(Quirk::EmptyFieldAbsent) && out.as_deref() == Some("") {
            return None;
        }
        out
    }
    fn present(&self, name: &str) -> bool {
        self.h.iter().any(|(k, _)| k.eq_ignore_ascii_case(name))
    }
    /// The value exactly as given (first line), for byte comparisons.
    fn raw(&self, name: &str) -> Option<&str> {
        self.h.iter().find(|(k, _)| k.eq_ignore_ascii_case(name)).map(|(_, v)| v.as_str())
    }
    fn directives(&self, name: &str) -> Directives {
        let v = self.get(name).unwrap_or_default();
        if self.p.has(Quirk::NaiveDirectives) { Directives::parse_naive(&v) } else { Directives::parse(&v) }
    }
}

/// Statuses `http-cache-semantics` 4.3.0 understands.
const HCS_UNDERSTOOD: [u16; 14] = [200, 203, 204, 300, 301, 302, 303, 307, 308, 404, 405, 410, 414, 501];
/// RFC 9110 §15.1: heuristically cacheable status codes.
pub const HEURISTIC_STATUSES: [u16; 12] = [200, 203, 204, 206, 300, 301, 308, 404, 405, 410, 414, 501];

/// Status codes RFC 9110 defines, minus 206 and 304 (a cache needs range
/// support to store 206, and 304 updates stored responses instead).
fn rfc_understood(s: u16) -> bool {
    matches!(s, 100 | 101 | 200..=205 | 300..=303 | 305 | 307 | 308 | 400..=417 | 421..=422 | 426 | 500..=505)
}

fn safe_method(m: &str) -> bool {
    matches!(m, "GET" | "HEAD" | "OPTIONS" | "TRACE")
}

/// Instants are milliseconds, like the JavaScript `Date` the library uses.
fn parse_date(v: Option<&str>, p: Profile, clock: i64) -> Option<f64> {
    let v = v?;
    if p.has(Quirk::V8Dates) { js::v8_date_parse(v) } else { date::parse(v, clock).map(|t| t as f64 * 1000.0) }
}

/// A delta-seconds argument under the profile: `Ok(Some(v))`, `Ok(None)` for a
/// missing directive, `Err(())` for an invalid argument (RFC reading).
fn seconds(d: &Directives, name: &str, p: Profile) -> Option<Result<f64, ()>> {
    let arg = d.arg(name)?;
    if p.has(Quirk::LenientNumbers) {
        Some(Ok(js::to_number_or_zero(arg)))
    } else {
        Some(cc::delta_seconds(arg).ok_or(()))
    }
}

/// The field names of a qualified directive (`no-cache="Set-Cookie"`),
/// lower-cased; `None` when it has no argument or an empty one.
fn field_list(d: &Directives, name: &str) -> Option<Vec<String>> {
    let Some(Some(a)) = d.arg(name) else { return None };
    let v: Vec<String> = a.split(',').map(|f| f.trim_matches([' ', '\t']).to_ascii_lowercase()).filter(|f| !f.is_empty()).collect();
    if v.is_empty() { None } else { Some(v) }
}

fn pragma_no_cache(v: Option<&str>, p: Profile) -> bool {
    let Some(v) = v else { return false };
    if p.has(Quirk::NaiveDirectives) {
        v.contains("no-cache")
    } else {
        v.split(',').any(|t| t.trim_matches([' ', '\t']).eq_ignore_ascii_case("no-cache"))
    }
}

/// Header fields whose values are comma-separated lists, so white space
/// around the commas can be normalised away when comparing `Vary` fields.
const LIST_FIELDS: [&str; 7] = ["accept", "accept-charset", "accept-encoding", "accept-language", "cache-control", "te", "via"];

fn vary_normalize(name: &str, v: &str) -> String {
    let v = v.trim_matches([' ', '\t']);
    if LIST_FIELDS.contains(&name) {
        let parts: Vec<&str> = v.split(',').map(|s| s.trim_matches([' ', '\t'])).filter(|s| !s.is_empty()).collect();
        parts.join(", ")
    } else {
        v.to_string()
    }
}

/// Decides storage, freshness, age and (if `s.next` is set) reuse; under the
/// RFC profile, also lists header advice ([`lint`]).
pub fn evaluate(s: &Scenario, p: Profile) -> Verdict {
    let mut v = evaluate_core(s, p);
    if p == Profile::RFC9111 {
        v.findings = lint::lint(s, &v);
    }
    v
}

/// [`evaluate`] without the header advice.
pub fn evaluate_core(s: &Scenario, p: Profile) -> Verdict {
    let shared = s.cache == CacheKind::Shared;
    let req = Fields { h: &s.request.headers, p };
    let res = Fields { h: &s.response.headers, p };
    let req_cc = req.directives("cache-control");
    let res_cc = res.directives("cache-control");
    let status = s.response.status;
    let method = s.request.method.as_str();
    let response_ms = s.response_time as f64 * 1000.0;
    let now_ms = s.now as f64 * 1000.0;

    let no_cache_fields = if p.has(Quirk::QualifiedNoCacheAsUnqualified) { None } else { field_list(&res_cc, "no-cache") };
    let private_fields = if p.has(Quirk::QualifiedPrivateAsUnqualified) { None } else { field_list(&res_cc, "private") };
    let res_no_cache = (res_cc.has("no-cache") && no_cache_fields.is_none())
        || (p.has(Quirk::ResponsePragma) && !res.present("cache-control") && pragma_no_cache(res.get("pragma").as_deref(), p));
    let explicit = (shared && res_cc.has("s-maxage")) || res_cc.has("max-age") || res.get("expires").is_some();

    // ---- §3 storing -----------------------------------------------------
    let mut store = Vec::new();
    let mut fail = Vec::new();
    if req_cc.has("no-store") {
        fail.push(step("request-no-store", "RFC 9111 §5.2.1.5", "the request says Cache-Control: no-store"));
    }
    match method {
        "GET" | "HEAD" => {}
        "POST" => {
            if !explicit {
                fail.push(step("post-needs-freshness", "RFC 9110 §9.3.3", "a POST response is only storable with explicit freshness (max-age, s-maxage or Expires)"));
            } else if !p.has(Quirk::PostWithoutContentLocation) {
                let cl = res.get("content-location");
                let ok = match (&cl, &s.request.url) {
                    (Some(cl), Some(url)) => cl == url || url.ends_with(cl.as_str()) && cl.starts_with('/'),
                    _ => false,
                };
                if !ok {
                    fail.push(step(
                        "post-needs-content-location",
                        "RFC 9110 §9.3.3",
                        "a POST response is only storable with a Content-Location equal to the request URI",
                    ));
                }
            }
        }
        m => fail.push(step("method-not-cacheable", "RFC 9111 §3", format!("the cache does not store responses to {m}"))),
    }
    let understood = |st: u16| if p.has(Quirk::UnderstoodStatusesOnly) { HCS_UNDERSTOOD.contains(&st) } else { rfc_understood(st) };
    let mut must_understand_ok = false;
    if p.has(Quirk::UnderstoodStatusesOnly) {
        if !HCS_UNDERSTOOD.contains(&status) {
            fail.push(step("status-not-understood", "RFC 9111 §3", format!("status {status} is not one the cache understands")));
        }
    } else if status < 200 {
        fail.push(step("status-not-final", "RFC 9111 §3", format!("status {status} is not final")));
    } else if status == 206 || status == 304 {
        let why = if status == 206 { "storing 206 needs range support" } else { "a 304 updates stored responses (§4.3.4) instead of being stored" };
        fail.push(step("status-not-understood", "RFC 9111 §3", format!("status {status}: {why}")));
    }
    if res_cc.has("must-understand") && !p.has(Quirk::MustUnderstandIgnored) && fail.iter().all(|f| f.rule != "status-not-understood" && f.rule != "status-not-final") {
        if understood(status) {
            must_understand_ok = true;
        } else {
            fail.push(step("must-understand", "RFC 9111 §5.2.2.3", format!("must-understand, and status {status} is not one the cache understands")));
        }
    }
    if res_cc.has("no-store") {
        if must_understand_ok {
            store.push(step("must-understand", "RFC 9111 §5.2.2.3", "must-understand with an understood status: no-store is ignored"));
        } else {
            fail.push(step("no-store", "RFC 9111 §5.2.2.5", "the response says Cache-Control: no-store"));
        }
    }
    let mut withheld: Vec<String> = no_cache_fields.clone().unwrap_or_default();
    if shared && res_cc.has("private") {
        match &private_fields {
            Some(f) => {
                store.push(step("private-fields", "RFC 9111 §5.2.2.7", format!("private=\"{}\": a shared cache stores the response without those fields", f.join(", "))));
                for x in f {
                    if !withheld.contains(x) {
                        withheld.push(x.clone());
                    }
                }
            }
            None => fail.push(step("private", "RFC 9111 §5.2.2.7", "Cache-Control: private keeps the response out of shared caches")),
        }
    }
    let auth_ok = res_cc.has("must-revalidate") || res_cc.has("public") || res_cc.has("s-maxage");
    let has_auth = if p.has(Quirk::EmptyFieldAbsent) { req.get("authorization").is_some() } else { req.present("authorization") };
    if shared && has_auth {
        if auth_ok {
            store.push(step("authorization-allowed", "RFC 9111 §3.5", "Authorization in the request, but must-revalidate, public or s-maxage allows a shared cache to store it"));
        } else {
            fail.push(step(
                "authorization",
                "RFC 9111 §3.5",
                "the request has Authorization and the response has none of must-revalidate, public, s-maxage",
            ));
        }
    }
    let private_mark = !shared && res_cc.has("private") && !p.has(Quirk::PrivateNotACacheableMark);
    let heuristic_status = HEURISTIC_STATUSES.contains(&status);
    let cacheable_mark = if res_cc.has("public") {
        Some("public")
    } else if private_mark {
        Some("private (in a private cache)")
    } else if res.get("expires").is_some() {
        Some("Expires")
    } else if res_cc.has("max-age") {
        Some("max-age")
    } else if shared && res_cc.has("s-maxage") {
        Some("s-maxage")
    } else if heuristic_status {
        Some("a heuristically cacheable status")
    } else {
        None
    };
    match cacheable_mark {
        Some(m) => store.push(step("cacheable", "RFC 9111 §3", format!("storable because of {m}"))),
        None => fail.push(step(
            "no-freshness",
            "RFC 9111 §3",
            format!("status {status} is not heuristically cacheable and the response has no max-age, s-maxage, Expires, public or private"),
        )),
    }
    let storable = fail.is_empty();
    if !storable {
        store = fail;
    }

    // ---- §4.2.1 freshness lifetime ----------------------------------------
    let date_ms = parse_date(res.get("date").as_deref(), p, s.response_time);
    let base_ms = date_ms.unwrap_or(response_ms);
    let mut freshness = Vec::new();
    let (lifetime, source) = if !storable {
        (0.0, Source::None)
    } else {
        lifetime(&res, &res_cc, shared, base_ms, res_no_cache, heuristic_status || res_cc.has("public") || private_mark, p, s.response_time, &mut freshness)
    };

    // ---- §4.2.3 age -----------------------------------------------------------
    let age_value = match res.get("age") {
        None => 0.0,
        Some(v) if p.has(Quirk::LenientNumbers) => js::to_number_or_zero(Some(&v)),
        Some(v) => {
            let first = v.split(',').next().unwrap_or("").trim_matches([' ', '\t']);
            cc::delta_seconds(Some(first)).unwrap_or(0.0)
        }
    };
    let resident_time = (now_ms - response_ms) / 1000.0;
    let age = if p.has(Quirk::AgeIgnoresDate) {
        Age {
            age_value,
            apparent_age: 0.0,
            corrected_age_value: age_value,
            corrected_initial_age: age_value,
            resident_time,
            current_age: age_value + resident_time,
        }
    } else {
        let apparent_age = date_ms.map_or(0.0, |d| ((response_ms - d) / 1000.0).max(0.0));
        let corrected_age_value = age_value + (s.response_time - s.request_time) as f64;
        let corrected_initial_age = apparent_age.max(corrected_age_value);
        Age { age_value, apparent_age, corrected_age_value, corrected_initial_age, resident_time, current_age: corrected_initial_age + resident_time }
    };
    let fresh = lifetime > age.current_age;

    // ---- stale permissions (§4.2.4, RFC 5861) --------------------------------
    let mut prohibit: Option<&'static str> = None;
    if !p.has(Quirk::StaleDespiteProhibition) {
        if res_no_cache {
            prohibit = Some("no-cache");
        } else if res_cc.has("must-revalidate") {
            prohibit = Some("must-revalidate");
        } else if shared && res_cc.has("proxy-revalidate") {
            prohibit = Some("proxy-revalidate");
        } else if shared && res_cc.has("s-maxage") {
            prohibit = Some("s-maxage");
        }
    }
    let window = |name: &str| -> f64 {
        if prohibit.is_some() {
            return 0.0;
        }
        match seconds(&res_cc, name, p) {
            Some(Ok(v)) => v,
            _ => 0.0,
        }
    };
    let swr = window("stale-while-revalidate");
    let sie = window("stale-if-error");
    let remaining = lifetime - age.current_age;
    let ttl_ms = if res_no_cache && !p.has(Quirk::NoCacheIsZeroLifetime) {
        0.0
    } else {
        js::round(0f64.max(remaining).max(remaining + sie).max(remaining + swr) * 1000.0)
    };

    // ---- §4 reuse ------------------------------------------------------------
    let mut reuse = match (&s.next, storable) {
        (Some(next), true) => Some(reuse(s, next, p, &res, &res_cc, res_no_cache, lifetime, &age, prohibit, swr)),
        _ => None,
    };
    if let (Some(r), Some(f)) = (reuse.as_mut(), &no_cache_fields) {
        if r.outcome.served_from_cache() {
            r.steps.push(step(
                "no-cache-fields",
                "RFC 9111 §5.2.2.4",
                format!("no-cache=\"{}\": served without those fields (they need revalidation)", f.join(", ")),
            ));
        }
    }
    if !storable {
        withheld.clear();
    }

    Verdict {
        cache: s.cache,
        profile: p,
        storable,
        store,
        lifetime,
        source,
        freshness,
        age,
        fresh,
        ttl_ms,
        reuse,
        withheld,
        revalidated: match (&s.validation, storable) {
            (Some(v), true) => Some(alloc::boxed::Box::new(revalidate(s, v, p))),
            _ => None,
        },
        findings: Vec::new(),
    }
}

/// The stored response after the origin answered a revalidation.
#[derive(Clone, Debug, PartialEq)]
pub struct Revalidated {
    /// A 304 that identifies the stored response (§4.3.4): it is updated.
    pub selected: bool,
    /// A full response: it replaces the stored one (§4.3.3).
    pub modified: bool,
    pub steps: Vec<Step>,
    /// The updated (or replacing) exchange, received at `now`.
    pub updated: Option<Scenario>,
    /// Its verdict at `now`.
    pub verdict: Option<Verdict>,
}

fn strip_weak(t: &str, p: Profile) -> &str {
    if p.has(Quirk::StrongMatchesWeakStored) {
        let t2 = js::trim(t);
        t2.strip_prefix("W/").unwrap_or(t)
    } else {
        t.trim_matches([' ', '\t']).strip_prefix("W/").unwrap_or(t.trim_matches([' ', '\t']))
    }
}

fn is_weak(t: &str) -> bool {
    js::trim(t).starts_with("W/")
}

/// §4.3.3 / §4.3.4 / §3.2: what a validation response does to the stored one.
pub fn revalidate(s: &Scenario, v: &Response, p: Profile) -> Revalidated {
    let stored = Fields { h: &s.response.headers, p };
    let got = Fields { h: &v.headers, p };
    let req = s.next.clone().unwrap_or_else(|| s.request.clone());
    let mut steps = Vec::new();
    let at = |resp: Response| Scenario {
        cache: s.cache,
        request: req.clone(),
        response: resp,
        request_time: s.now,
        response_time: s.now,
        now: s.now,
        next: None,
        validation: None,
    };
    if v.status != 304 {
        steps.push(step("full-response", "RFC 9111 §4.3.3", format!("status {}: the full response replaces the stored one", v.status)));
        let u = at(v.clone());
        let verdict = evaluate_core(&u, p);
        return Revalidated { selected: false, modified: true, steps, updated: Some(u), verdict: Some(verdict) };
    }
    let (se, ge) = (stored.get("etag").filter(|t| !t.is_empty()), got.get("etag").filter(|t| !t.is_empty()));
    let (sl, gl) = (stored.get("last-modified").filter(|t| !t.is_empty()), got.get("last-modified").filter(|t| !t.is_empty()));
    let selected = match (&ge, &se) {
        (Some(g), _) if !is_weak(g) => {
            // strong validator in the 304
            let ok = se.as_deref().is_some_and(|x| (p.has(Quirk::StrongMatchesWeakStored) || !is_weak(x)) && strip_weak(x, p) == g.as_str());
            steps.push(step("strong-validator", "RFC 9111 §4.3.4", if ok { "the 304's strong ETag matches the stored ETag" } else { "the 304's strong ETag does not match the stored response" }));
            ok
        }
        (Some(g), Some(x)) => {
            let ok = strip_weak(x, p) == strip_weak(g, p);
            steps.push(step("weak-validator", "RFC 9111 §4.3.4", if ok { "the 304's weak ETag matches the stored ETag" } else { "the 304's ETag does not match the stored ETag" }));
            ok
        }
        _ if sl.is_some() => {
            let ok = sl == gl;
            steps.push(step("last-modified", "RFC 9111 §4.3.4", if ok { "the 304's Last-Modified matches the stored one" } else { "the stored response has Last-Modified and the 304 does not repeat it" }));
            ok
        }
        _ => {
            let ok = se.is_none() && ge.is_none() && gl.is_none();
            steps.push(step("no-validator", "RFC 9111 §4.3.4", if ok { "neither has a validator: the only stored response is selected" } else { "the 304's validators match nothing stored" }));
            ok
        }
    };
    if !selected {
        steps.push(step("not-selected", "RFC 9111 §4.3.4", "the 304 cannot update the stored response; the request must be repeated without preconditions"));
        return Revalidated { selected: false, modified: false, steps, updated: None, verdict: None };
    }
    // §3.2: add each header field of the 304, replacing stored values, except
    // Content-Length (and, as browsers and http-cache-semantics do, the
    // fields describing the stored bytes: Content-Encoding, Transfer-Encoding,
    // Content-Range).
    const KEEP: [&str; 4] = ["content-length", "content-encoding", "transfer-encoding", "content-range"];
    let mut headers: Headers = s.response.headers.clone();
    let mut names: Vec<String> = Vec::new();
    for (k, _) in &v.headers {
        let k = k.to_ascii_lowercase();
        if !names.contains(&k) {
            names.push(k);
        }
    }
    for name in &names {
        if KEEP.contains(&name.as_str()) {
            continue;
        }
        let had = headers.iter().any(|(k, _)| k.eq_ignore_ascii_case(name));
        if !had && p.has(Quirk::MergeOnlyExistingFields) {
            steps.push(step("field-dropped", Quirk::MergeOnlyExistingFields.clause(), format!("{name} from the 304 is dropped: the stored response had none (quirk merge-only-existing-fields)")));
            continue;
        }
        let new: Vec<(String, String)> = v.headers.iter().filter(|(k, _)| k.eq_ignore_ascii_case(name)).cloned().collect();
        if had {
            let pos = headers.iter().position(|(k, _)| k.eq_ignore_ascii_case(name)).unwrap();
            headers.retain(|(k, _)| !k.eq_ignore_ascii_case(name));
            for (i, h) in new.into_iter().enumerate() {
                headers.insert(pos.min(headers.len()) + i, h);
            }
        } else {
            headers.extend(new);
        }
    }
    if !p.has(Quirk::NoDateAdded) && !got.present("date") {
        headers.retain(|(k, _)| !k.eq_ignore_ascii_case("date"));
        headers.push(("date".into(), date::format(s.now)));
        steps.push(step("date-added", "RFC 9110 §6.6.1", "the 304 has no Date: the receipt time is recorded as Date"));
    }
    if !p.has(Quirk::KeepsStoredAge) && !got.present("age") && stored.present("age") {
        headers.retain(|(k, _)| !k.eq_ignore_ascii_case("age"));
        steps.push(step("age-reset", "RFC 9111 §4.2", "validated by the origin: the stored Age no longer applies"));
    }
    steps.push(step("updated", "RFC 9111 §3.2", "the stored response is updated with the 304's header fields"));
    let u = at(Response { status: s.response.status, headers });
    let verdict = evaluate_core(&u, p);
    Revalidated { selected: true, modified: false, steps, updated: Some(u), verdict: Some(verdict) }
}

#[allow(clippy::too_many_arguments)]
fn lifetime(
    res: &Fields,
    cc: &Directives,
    shared: bool,
    base_ms: f64,
    no_cache: bool,
    heuristic_ok: bool,
    p: Profile,
    clock: i64,
    out: &mut Vec<Step>,
) -> (f64, Source) {
    if p.has(Quirk::NoCacheIsZeroLifetime) && no_cache {
        out.push(step("no-cache-zero", Quirk::NoCacheIsZeroLifetime.clause(), "no-cache: lifetime 0 (quirk no-cache-is-zero-lifetime)"));
        return (0.0, Source::Forced);
    }
    if p.has(Quirk::SetCookieZeroInShared) && shared && res.get("set-cookie").is_some() && !cc.has("public") && !cc.has("immutable") {
        out.push(step("set-cookie-zero", Quirk::SetCookieZeroInShared.clause(), "Set-Cookie in a shared cache without public: lifetime 0 (quirk set-cookie-zero-in-shared)"));
        return (0.0, Source::Forced);
    }
    if p.has(Quirk::VaryStarZeroLifetime) && res.raw("vary") == Some("*") {
        out.push(step("vary-star-zero", Quirk::VaryStarZeroLifetime.clause(), "Vary: * gives lifetime 0 (quirk vary-star-zero-lifetime)"));
        return (0.0, Source::Forced);
    }
    let invalid = |out: &mut Vec<Step>, name: &str| {
        out.push(step("invalid-freshness", "RFC 9111 §4.2.1", format!("{name} has an invalid argument; the response is treated as stale")));
        (0.0, Source::Forced)
    };
    if shared {
        if p.has(Quirk::ProxyRevalidateZero) && cc.has("proxy-revalidate") {
            out.push(step("proxy-revalidate-zero", Quirk::ProxyRevalidateZero.clause(), "proxy-revalidate in a shared cache: lifetime 0 (quirk proxy-revalidate-zero)"));
            return (0.0, Source::Forced);
        }
        if cc.has("s-maxage") {
            return match seconds(cc, "s-maxage", p) {
                Some(Ok(v)) => {
                    out.push(step("s-maxage", "RFC 9111 §4.2.1", format!("s-maxage={v} (a shared cache uses it over max-age and Expires)")));
                    (v, Source::SMaxAge)
                }
                _ => invalid(out, "s-maxage"),
            };
        }
    }
    if cc.has("max-age") {
        return match seconds(cc, "max-age", p) {
            Some(Ok(v)) => {
                out.push(step("max-age", "RFC 9111 §4.2.1", format!("max-age={v}")));
                (v, Source::MaxAge)
            }
            _ => invalid(out, "max-age"),
        };
    }
    let min_ttl = if p.has(Quirk::ImmutableMinTtl) && cc.has("immutable") { 86_400_000.0 } else { 0.0 };
    if let Some(e) = res.get("expires") {
        let exp = parse_date(Some(&e), p, clock);
        return match exp {
            Some(x) if x >= base_ms => {
                let v = (x - base_ms) / 1000.0;
                out.push(step("expires", "RFC 9111 §4.2.1", format!("Expires - Date = {v} s")));
                if min_ttl > v {
                    out.push(step("immutable-min-ttl", Quirk::ImmutableMinTtl.clause(), "immutable raises the lifetime to 86400000 s (quirk immutable-min-ttl)"));
                    return (min_ttl, Source::Forced);
                }
                (v, Source::Expires)
            }
            Some(_) => {
                out.push(step("expires-past", "RFC 9111 §4.2.1", "Expires is not after Date: already stale"));
                (0.0, Source::Expires)
            }
            None => {
                out.push(step("expires-invalid", "RFC 9111 §5.3", "Expires is not a valid HTTP-date: treated as already expired"));
                (0.0, Source::Expires)
            }
        };
    }
    // §4.2.2 heuristic
    if heuristic_ok {
        if let Some(lm) = parse_date(res.get("last-modified").as_deref(), p, clock) {
            if base_ms > lm {
                let v = (base_ms - lm) / 1000.0 * 0.1;
                out.push(step("heuristic", "RFC 9111 §4.2.2", format!("no explicit freshness: 10% of Date - Last-Modified = {v} s")));
                if min_ttl > v {
                    out.push(step("immutable-min-ttl", Quirk::ImmutableMinTtl.clause(), "immutable raises the lifetime to 86400000 s (quirk immutable-min-ttl)"));
                    return (min_ttl, Source::Forced);
                }
                return (v, Source::Heuristic);
            }
        }
    }
    if min_ttl > 0.0 {
        out.push(step("immutable-min-ttl", Quirk::ImmutableMinTtl.clause(), "immutable gives the lifetime 86400000 s (quirk immutable-min-ttl)"));
        return (min_ttl, Source::Forced);
    }
    out.push(step("no-lifetime", "RFC 9111 §4.2.2", "no explicit freshness and no usable Last-Modified: lifetime 0 (stale at once)"));
    (0.0, Source::None)
}

#[allow(clippy::too_many_arguments)]
fn reuse(
    s: &Scenario,
    next: &Request,
    p: Profile,
    res: &Fields,
    res_cc: &Directives,
    res_no_cache: bool,
    lifetime: f64,
    age: &Age,
    prohibit: Option<&'static str>,
    swr: f64,
) -> Reuse {
    let nreq = Fields { h: &next.headers, p };
    let req_cc = nreq.directives("cache-control");
    let stored = s.request.method.as_str();
    let nm = next.method.as_str();
    let mut steps = Vec::new();

    // Vary (§4.1)
    let vary_ok = {
        let mut ok = true;
        if let Some(v) = res.get("vary") {
            let lower = if p.has(Quirk::NaiveDirectives) { js::trim(&v).to_ascii_lowercase() } else { v.to_ascii_lowercase() };
            for name in lower.split(',') {
                let name = if p.has(Quirk::NaiveDirectives) { js::trim(name) } else { name.trim_matches([' ', '\t']) };
                if name.is_empty() && !p.has(Quirk::NaiveDirectives) {
                    continue;
                }
                if name == "*" {
                    steps.push(step("vary-star", "RFC 9111 §4.1", "Vary: * never matches"));
                    ok = false;
                    break;
                }
                let old = Fields { h: &s.request.headers, p };
                let same = if p.has(Quirk::VaryExactBytes) {
                    old.raw(name).filter(|v| !v.is_empty()) == nreq.raw(name).filter(|v| !v.is_empty())
                } else {
                    let a = old.get(name).map(|v| vary_normalize(name, &v));
                    let b = nreq.get(name).map(|v| vary_normalize(name, &v));
                    a == b
                };
                if !same {
                    steps.push(step("vary-mismatch", "RFC 9111 §4.1", format!("Vary: {name} differs from the stored request")));
                    ok = false;
                    break;
                }
            }
        }
        ok
    };
    let method_ok = |allow_head: bool| -> bool {
        if p.has(Quirk::SameMethodOnly) {
            stored == nm || (allow_head && nm == "HEAD")
        } else {
            match stored {
                "GET" | "POST" => nm == "GET" || nm == "HEAD",
                m => m == nm,
            }
        }
    };
    // Validators sent with a revalidation (§4.3.1).
    let validators = |steps: &mut Vec<Step>| -> (Option<String>, Option<String>) {
        if !(method_ok(true) && vary_ok) {
            return (None, None);
        }
        let mut inm = nreq.get("if-none-match");
        if let Some(tag) = res.get("etag").filter(|t| !t.is_empty()) {
            inm = Some(match inm {
                Some(i) => format!("{i}, {tag}"),
                None => tag,
            });
        }
        let mut ims = nreq.get("if-modified-since");
        let forbids_weak = p.has(Quirk::WeakValidatorsDropped)
            && (nreq.get("accept-ranges").is_some() || nreq.get("if-match").is_some() || nreq.get("if-unmodified-since").is_some() || stored != "GET");
        if forbids_weak {
            ims = None;
            if let Some(i) = inm {
                let kept: Vec<&str> = i.split(',').filter(|t| !js::trim(t).starts_with("W/")).collect();
                inm = if kept.is_empty() { None } else { Some(js::trim(&kept.join(",")).to_string()) };
            }
            steps.push(step("weak-validators-dropped", Quirk::WeakValidatorsDropped.clause(), "If-Modified-Since and weak ETags dropped (quirk weak-validators-dropped)"));
        } else if ims.is_none() {
            ims = res.get("last-modified").filter(|v| !v.is_empty());
        }
        (inm, ims)
    };
    let done = |outcome: Outcome, mut steps: Vec<Step>| -> Reuse {
        let (inm, ims) = if matches!(outcome, Outcome::Validate | Outcome::StaleWhileRevalidate) { validators(&mut steps) } else { (None, None) };
        let outcome = if outcome == Outcome::Validate && inm.is_none() && ims.is_none() && !(method_ok(true) && vary_ok) { Outcome::Forward } else { outcome };
        Reuse { outcome, steps, if_none_match: inm, if_modified_since: ims }
    };
    let only_if_cached = !p.has(Quirk::OnlyIfCachedIgnored) && req_cc.has("only-if-cached");
    let contact = |outcome: Outcome, mut steps: Vec<Step>| -> Reuse {
        if only_if_cached {
            steps.push(step("only-if-cached", "RFC 9111 §5.2.1.7", "only-if-cached: the cache answers 504 instead of contacting the origin"));
            return Reuse { outcome: Outcome::GatewayTimeout, steps, if_none_match: None, if_modified_since: None };
        }
        done(outcome, steps)
    };

    if !p.has(Quirk::NonSafeFromCache) && !safe_method(nm) {
        steps.push(step("not-safe-method", "RFC 9111 §4, §4.4", format!("{nm} is not a safe method: written through to the origin, and a non-error response invalidates the stored response")));
        return Reuse { outcome: Outcome::WriteThrough, steps, if_none_match: None, if_modified_since: None };
    }
    if p.has(Quirk::MustRevalidateWhileFresh) && res_cc.has("must-revalidate") {
        steps.push(step("must-revalidate-always", Quirk::MustRevalidateWhileFresh.clause(), "must-revalidate: revalidated on every use (quirk must-revalidate-while-fresh)"));
        return contact(Outcome::Validate, steps);
    }
    if !method_ok(false) {
        steps.push(step("method-mismatch", "RFC 9111 §4", format!("a stored response to {stored} cannot answer {nm}")));
        return contact(if method_ok(true) { Outcome::Validate } else { Outcome::Forward }, steps);
    }
    if !vary_ok {
        return contact(Outcome::Forward, steps);
    }
    if res_no_cache && !p.has(Quirk::NoCacheIsZeroLifetime) {
        steps.push(step("no-cache", "RFC 9111 §5.2.2.4", "the response says no-cache: every reuse needs validation"));
        return contact(Outcome::Validate, steps);
    }
    let req_pragma = pragma_no_cache(nreq.get("pragma").as_deref(), p) && (p.has(Quirk::RequestPragmaAlways) || !nreq.present("cache-control"));
    if req_cc.has("no-cache") || req_pragma {
        steps.push(step("request-no-cache", "RFC 9111 §5.2.1.4", "the request says no-cache (or Pragma: no-cache)"));
        return contact(Outcome::Validate, steps);
    }
    let cur = age.current_age;
    match seconds(&req_cc, "max-age", p).filter(|_| req_cc.has("max-age")) {
        Some(Ok(v)) if cur > v => {
            steps.push(step("request-max-age", "RFC 9111 §5.2.1.1", format!("the request accepts age <= {v} s, the stored response is {cur} s old")));
            return contact(Outcome::Validate, steps);
        }
        Some(Err(())) => steps.push(step("request-max-age-invalid", "RFC 9111 §5.2.1.1", "request max-age has an invalid argument: ignored")),
        _ => {}
    }
    match seconds(&req_cc, "min-fresh", p).filter(|_| req_cc.has("min-fresh")) {
        Some(Ok(v)) if lifetime - cur < v => {
            steps.push(step("request-min-fresh", "RFC 9111 §5.2.1.3", format!("the request wants {v} s of freshness left, the stored response has {} s", lifetime - cur)));
            return contact(Outcome::Validate, steps);
        }
        Some(Err(())) => steps.push(step("request-min-fresh-invalid", "RFC 9111 §5.2.1.3", "request min-fresh has an invalid argument: ignored")),
        _ => {}
    }
    if lifetime > cur {
        steps.push(step("fresh", "RFC 9111 §4.2", format!("fresh: age {cur} s < lifetime {lifetime} s")));
        return done(Outcome::Fresh, steps);
    }
    let staleness = cur - lifetime;
    steps.push(step("stale", "RFC 9111 §4.2", format!("stale: age {cur} s >= lifetime {lifetime} s")));
    if let Some(why) = prohibit {
        steps.push(step("stale-prohibited", "RFC 9111 §4.2.4", format!("{why} forbids serving it stale")));
        return contact(Outcome::Validate, steps);
    }
    // max-stale (§5.2.1.2)
    if let Some(arg) = req_cc.arg("max-stale") {
        let ok = match arg {
            None if p.has(Quirk::LenientNumbers) => true,
            None => true,
            Some(v) if p.has(Quirk::LenientNumbers) => js::to_number(v).is_some_and(|n| if p.has(Quirk::MaxStaleExclusive) { n > staleness } else { n >= staleness }),
            Some(v) => cc::delta_seconds(Some(v)).is_some_and(|n| if p.has(Quirk::MaxStaleExclusive) { n > staleness } else { n >= staleness }),
        };
        if ok {
            steps.push(step("max-stale", "RFC 9111 §5.2.1.2", format!("the request accepts it {staleness} s stale")));
            return done(Outcome::Stale, steps);
        }
    }
    if swr > 0.0 && lifetime + swr > cur {
        steps.push(step("stale-while-revalidate", "RFC 5861 §3", format!("within stale-while-revalidate={swr}: served stale, revalidated in the background")));
        return done(Outcome::StaleWhileRevalidate, steps);
    }
    contact(Outcome::Validate, steps)
}

/// `date::format` re-exported for callers building scenarios.
pub fn http_date(t: i64) -> String {
    date::format(t)
}
