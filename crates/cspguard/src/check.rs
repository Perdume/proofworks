//! The allow/block decision: given the policies of a document, may this load,
//! this inline code, this eval run?
//!
//! Every policy decides on its own; a load runs only when no enforced policy
//! blocks it, and each policy that does not allow it reports a violation
//! (report-only policies only report). For each policy the [`Verdict`] names
//! the effective directive (what the browser's `securitypolicyviolation` event
//! calls `effectiveDirective`), the directive of the policy that decided after
//! the fallback chain, and why.
use alloc::string::{String, ToString};
use alloc::vec::Vec;
use core::fmt;

use crate::directive::DirectiveName;
use crate::hash::Algorithm;
use crate::matching::{Match, Matcher, SelfOrigin, list_allows};
use crate::policy::{Disposition, Policy, parse_header, parse_meta};
use crate::source::{SourceList, parse_unquoted_hash};
use crate::url::Url;

/// What a request fetches; decides the effective directive.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Destination {
    /// `<script src>`, module imports.
    Script,
    /// `<link rel=stylesheet>`, `@import`.
    Style,
    /// `<img>`, CSS images, favicons.
    Image,
    /// `@font-face`, `FontFace`.
    Font,
    /// `fetch()`, `XMLHttpRequest`, `WebSocket`, `EventSource`, `sendBeacon`.
    Connect,
    /// `<audio>`, `<video>`, `<track>`.
    Media,
    /// `<object>`, `<embed>`.
    Object,
    /// `<iframe>`, `<frame>` navigations (checked in the browser process).
    Frame,
    /// `<fencedframe>` navigations.
    FencedFrame,
    /// `Worker`, `SharedWorker`, `navigator.serviceWorker.register`.
    Worker,
    /// `<link rel=manifest>`.
    Manifest,
    /// `<base href>` (`base-uri`, no fallback).
    BaseUri,
    /// `<form action>` submissions (`form-action`, no fallback).
    FormAction,
}

impl Destination {
    /// All destinations, for listings.
    pub const ALL: [Destination; 13] = [
        Destination::Script,
        Destination::Style,
        Destination::Image,
        Destination::Font,
        Destination::Connect,
        Destination::Media,
        Destination::Object,
        Destination::Frame,
        Destination::FencedFrame,
        Destination::Worker,
        Destination::Manifest,
        Destination::BaseUri,
        Destination::FormAction,
    ];

    /// The name used on the command line.
    pub fn name(self) -> &'static str {
        match self {
            Destination::Script => "script",
            Destination::Style => "style",
            Destination::Image => "img",
            Destination::Font => "font",
            Destination::Connect => "connect",
            Destination::Media => "media",
            Destination::Object => "object",
            Destination::Frame => "frame",
            Destination::FencedFrame => "fencedframe",
            Destination::Worker => "worker",
            Destination::Manifest => "manifest",
            Destination::BaseUri => "base",
            Destination::FormAction => "form",
        }
    }

    /// Look a command-line name up (a few aliases are accepted).
    pub fn parse(s: &str) -> Option<Destination> {
        Some(match s {
            "script" => Destination::Script,
            "style" | "stylesheet" | "css" => Destination::Style,
            "img" | "image" => Destination::Image,
            "font" => Destination::Font,
            "connect" | "fetch" | "xhr" | "websocket" | "ws" | "eventsource" | "beacon" => Destination::Connect,
            "media" | "audio" | "video" | "track" => Destination::Media,
            "object" | "embed" => Destination::Object,
            "frame" | "iframe" => Destination::Frame,
            "fencedframe" => Destination::FencedFrame,
            "worker" | "sharedworker" | "serviceworker" => Destination::Worker,
            "manifest" => Destination::Manifest,
            "base" | "base-uri" => Destination::BaseUri,
            "form" | "form-action" => Destination::FormAction,
            _ => return None,
        })
    }

    /// The effective directive of a request for this destination.
    pub fn effective_directive(self) -> DirectiveName {
        match self {
            Destination::Script => DirectiveName::ScriptSrcElem,
            Destination::Style => DirectiveName::StyleSrcElem,
            Destination::Image => DirectiveName::ImgSrc,
            Destination::Font => DirectiveName::FontSrc,
            Destination::Connect => DirectiveName::ConnectSrc,
            Destination::Media => DirectiveName::MediaSrc,
            Destination::Object => DirectiveName::ObjectSrc,
            Destination::Frame => DirectiveName::FrameSrc,
            Destination::FencedFrame => DirectiveName::FencedFrameSrc,
            Destination::Worker => DirectiveName::WorkerSrc,
            Destination::Manifest => DirectiveName::ManifestSrc,
            Destination::BaseUri => DirectiveName::BaseUri,
            Destination::FormAction => DirectiveName::FormAction,
        }
    }

    /// Which of Chromium's matchers decides it.
    pub fn matcher(self) -> Matcher {
        match self {
            Destination::Frame | Destination::FencedFrame => Matcher::Browser,
            _ => Matcher::Renderer,
        }
    }
}

/// A request to check.
#[derive(Clone, Debug)]
pub struct Request<'a> {
    /// What it fetches.
    pub destination: Destination,
    /// The URL (after any redirect, when `redirected`).
    pub url: &'a Url,
    /// The element's `nonce` attribute ("" when none). Only scripts and
    /// stylesheets use it.
    pub nonce: &'a str,
    /// The element's `integrity` attribute ("" when none). Only scripts use it.
    pub integrity: &'a str,
    /// Whether the HTML parser created the element. Scripts inserted by other
    /// scripts are not parser-inserted, which `'strict-dynamic'` allows.
    pub parser_inserted: bool,
    /// The URL was reached through a redirect: source paths are ignored.
    pub redirected: bool,
}

impl<'a> Request<'a> {
    /// A parser-inserted request without nonce or integrity.
    pub fn new(destination: Destination, url: &'a Url) -> Request<'a> {
        Request { destination, url, nonce: "", integrity: "", parser_inserted: true, redirected: false }
    }
}

/// Kinds of inline code.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InlineKind {
    /// `<script>...</script>`.
    Script,
    /// `<style>...</style>`.
    Style,
    /// An event handler attribute (`onclick="..."`).
    ScriptAttribute,
    /// A `style="..."` attribute.
    StyleAttribute,
    /// A `javascript:` URL navigation; the content is the whole URL.
    Navigation,
    /// `<script type=speculationrules>`.
    SpeculationRules,
}

impl InlineKind {
    /// The name used on the command line.
    pub fn name(self) -> &'static str {
        match self {
            InlineKind::Script => "inline-script",
            InlineKind::Style => "inline-style",
            InlineKind::ScriptAttribute => "script-attr",
            InlineKind::StyleAttribute => "style-attr",
            InlineKind::Navigation => "javascript-url",
            InlineKind::SpeculationRules => "speculationrules",
        }
    }

    /// Look a command-line name up.
    pub fn parse(s: &str) -> Option<InlineKind> {
        Some(match s {
            "inline-script" => InlineKind::Script,
            "inline-style" => InlineKind::Style,
            "script-attr" | "event-handler" => InlineKind::ScriptAttribute,
            "style-attr" => InlineKind::StyleAttribute,
            "javascript-url" | "javascript" => InlineKind::Navigation,
            "speculationrules" => InlineKind::SpeculationRules,
            _ => return None,
        })
    }

    /// The effective directive (Chromium's `EffectiveDirectiveForInlineCheck`).
    pub fn effective_directive(self) -> DirectiveName {
        match self {
            InlineKind::Script | InlineKind::Navigation | InlineKind::SpeculationRules => DirectiveName::ScriptSrcElem,
            InlineKind::ScriptAttribute => DirectiveName::ScriptSrcAttr,
            InlineKind::Style => DirectiveName::StyleSrcElem,
            InlineKind::StyleAttribute => DirectiveName::StyleSrcAttr,
        }
    }

    fn is_script(self) -> bool {
        !matches!(self, InlineKind::Style | InlineKind::StyleAttribute)
    }

    /// Hashes only apply to attributes and `javascript:` URLs with `'unsafe-hashes'`.
    fn needs_unsafe_hashes(self) -> bool {
        matches!(self, InlineKind::ScriptAttribute | InlineKind::StyleAttribute | InlineKind::Navigation)
    }

    /// Whether a nonce can apply (inline `<script>` and `<style>`).
    pub fn takes_nonce(self) -> bool {
        matches!(self, InlineKind::Script | InlineKind::Style | InlineKind::SpeculationRules)
    }
}

/// Inline code to check.
#[derive(Clone, Debug)]
pub struct Inline<'a> {
    /// What kind.
    pub kind: InlineKind,
    /// The text that is hashed: the element's text, the attribute value, or
    /// the whole `javascript:` URL.
    pub content: &'a str,
    /// The element's nonce ("" when none, or when the element is not
    /// nonceable: see [`is_nonceable`]). Ignored for attributes and URLs.
    pub nonce: &'a str,
    /// Whether the HTML parser created the `<script>`.
    pub parser_inserted: bool,
}

impl<'a> Inline<'a> {
    /// Parser-inserted inline code without a nonce.
    pub fn new(kind: InlineKind, content: &'a str) -> Inline<'a> {
        Inline { kind, content, nonce: "", parser_inserted: true }
    }
}

/// Run-time code generation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EvalKind {
    /// `eval()`, `new Function()`, `setTimeout(string)` of a plain string,
    /// with no Trusted Types default policy to turn it into a `TrustedScript`.
    Eval,
    /// The same with a `TrustedScript` (or a string the default policy
    /// accepted): the Trusted Types check passes, and `'trusted-types-eval'`
    /// allows it when Trusted Types are enforced.
    TrustedScript,
    /// `WebAssembly.compile()` and friends.
    Wasm,
}

/// Chromium's dangling-markup guard (`IsNonceableElement`): a `nonce` only
/// counts when no attribute name or value contains `<script`, `<style` or
/// `<link` (ASCII case-insensitive) and the tag had no duplicate attribute.
pub fn is_nonceable(attributes: &[(&str, &str)], had_duplicate_attribute: bool) -> bool {
    if had_duplicate_attribute {
        return false;
    }
    let bad = |s: &str| {
        let l = s.to_ascii_lowercase();
        l.contains("<script") || l.contains("<style") || l.contains("<link")
    };
    !attributes.iter().any(|(n, v)| bad(n) || bad(v))
}

/// Why a policy allowed or did not allow something.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Reason {
    /// No directive in the fallback chain: nothing restricts this.
    NoDirective,
    /// `*` matched.
    Star,
    /// `'self'` matched.
    SelfKeyword,
    /// This host-source or scheme-source matched.
    Source(String),
    /// The element's nonce matched.
    Nonce,
    /// The content's hash (or the script's `integrity` hashes) matched.
    Hash(String),
    /// Every hash in the `integrity` attribute is in the list.
    Integrity,
    /// `'strict-dynamic'` allows scripts inserted by other scripts.
    StrictDynamic,
    /// `'strict-dynamic'` in the worker directive allows every worker.
    StrictDynamicWorker,
    /// `'unsafe-inline'`.
    UnsafeInline,
    /// `'unsafe-eval'` (or `'wasm-unsafe-eval'` for WebAssembly).
    UnsafeEval,
    /// `'trusted-types-eval'` while Trusted Types are enforced.
    TrustedTypesEval,
    /// `<object>`, `<embed>` and frames may always load `about:` URLs.
    AboutUrl,
    /// Violation: the URL matched no expression.
    NoMatch,
    /// Violation: the URL matched `.0`, but `'strict-dynamic'` turns
    /// host-sources, `'self'` and `*` off for parser-inserted scripts.
    StrictDynamicIgnoresHosts(String),
    /// Violation: inline code needs a nonce, a hash or `'unsafe-inline'`.
    InlineBlocked {
        /// `'unsafe-inline'` is present but ignored (nonce or hash present, or
        /// `'strict-dynamic'` in a script directive).
        unsafe_inline_ignored: bool,
        /// A hash of this content is in the list, but the kind needs
        /// `'unsafe-hashes'`.
        hash_needs_unsafe_hashes: bool,
    },
    /// Violation: eval needs `'unsafe-eval'`.
    EvalBlocked,
    /// Violation: `require-trusted-types-for 'script'` rejects a plain string.
    TrustedTypesSink,
    /// Violation: WebAssembly needs `'wasm-unsafe-eval'` or `'unsafe-eval'`.
    WasmBlocked,
}

impl Reason {
    /// A stable kebab-case name (used by the CLI's `--json`).
    pub fn code(&self) -> &'static str {
        match self {
            Reason::NoDirective => "no-directive",
            Reason::Star => "star",
            Reason::SelfKeyword => "self",
            Reason::Source(_) => "source",
            Reason::Nonce => "nonce",
            Reason::Hash(_) => "hash",
            Reason::Integrity => "integrity",
            Reason::StrictDynamic => "strict-dynamic",
            Reason::StrictDynamicWorker => "strict-dynamic-worker",
            Reason::UnsafeInline => "unsafe-inline",
            Reason::UnsafeEval => "unsafe-eval",
            Reason::TrustedTypesEval => "trusted-types-eval",
            Reason::AboutUrl => "about-url",
            Reason::NoMatch => "no-match",
            Reason::StrictDynamicIgnoresHosts(_) => "strict-dynamic-ignores-hosts",
            Reason::InlineBlocked { .. } => "inline-blocked",
            Reason::EvalBlocked => "eval-blocked",
            Reason::TrustedTypesSink => "trusted-types-sink",
            Reason::WasmBlocked => "wasm-blocked",
        }
    }

    /// Whether the policy did not allow it (a violation).
    pub fn is_violation(&self) -> bool {
        matches!(
            self,
            Reason::NoMatch
                | Reason::StrictDynamicIgnoresHosts(_)
                | Reason::InlineBlocked { .. }
                | Reason::EvalBlocked
                | Reason::TrustedTypesSink
                | Reason::WasmBlocked
        )
    }
}

impl fmt::Display for Reason {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Reason::NoDirective => f.write_str("no directive applies"),
            Reason::Star => f.write_str("matches *"),
            Reason::SelfKeyword => f.write_str("matches 'self'"),
            Reason::Source(s) => write!(f, "matches {s}"),
            Reason::Nonce => f.write_str("the nonce matches"),
            Reason::Hash(h) => write!(f, "the hash matches {h}"),
            Reason::Integrity => f.write_str("every integrity hash is listed"),
            Reason::StrictDynamic => f.write_str("'strict-dynamic' allows scripts inserted by script"),
            Reason::StrictDynamicWorker => f.write_str("'strict-dynamic' allows every worker"),
            Reason::UnsafeInline => f.write_str("'unsafe-inline'"),
            Reason::UnsafeEval => f.write_str("'unsafe-eval' (or 'wasm-unsafe-eval')"),
            Reason::TrustedTypesEval => f.write_str("'trusted-types-eval' with Trusted Types enforced"),
            Reason::AboutUrl => f.write_str("about: URLs are not checked here"),
            Reason::NoMatch => f.write_str("matches no source expression"),
            Reason::StrictDynamicIgnoresHosts(s) => {
                write!(f, "matches {s}, but 'strict-dynamic' turns host-sources, 'self' and * off here")
            }
            Reason::InlineBlocked { unsafe_inline_ignored, hash_needs_unsafe_hashes } => {
                f.write_str("inline code needs a nonce, a hash or 'unsafe-inline'")?;
                if *unsafe_inline_ignored {
                    f.write_str("; 'unsafe-inline' is ignored (a nonce or hash is listed, or 'strict-dynamic')")?;
                }
                if *hash_needs_unsafe_hashes {
                    f.write_str("; the hash is listed but this kind needs 'unsafe-hashes'")?;
                }
                Ok(())
            }
            Reason::EvalBlocked => f.write_str("eval needs 'unsafe-eval'"),
            Reason::TrustedTypesSink => {
                f.write_str("Trusted Types are required for scripts and a plain string is not a TrustedScript")
            }
            Reason::WasmBlocked => f.write_str("WebAssembly needs 'wasm-unsafe-eval' or 'unsafe-eval'"),
        }
    }
}

/// One policy's decision.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PolicyVerdict {
    /// Index into [`Page::policies`].
    pub policy: usize,
    /// The policy's disposition.
    pub disposition: Disposition,
    /// The effective directive of the check (`securitypolicyviolation`'s
    /// `effectiveDirective`).
    pub effective: DirectiveName,
    /// The directive of this policy that decided, after fallback; `None`
    /// when no directive applies.
    pub directive: Option<DirectiveName>,
    /// Why.
    pub reason: Reason,
    /// The decision is about [`Verdict::upgraded_url`], the URL after
    /// `upgrade-insecure-requests`; `false`: about the URL as written (the
    /// same URL when nothing was upgraded).
    pub upgraded: bool,
}

impl PolicyVerdict {
    /// The policy does not allow it (it blocks when enforced, reports when
    /// report-only).
    pub fn is_violation(&self) -> bool {
        self.reason.is_violation()
    }

    /// This policy blocks it.
    pub fn blocks(&self) -> bool {
        self.is_violation() && self.disposition == Disposition::Enforce
    }
}

/// The decision across all policies.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Verdict {
    /// No enforced policy blocks it.
    pub allowed: bool,
    /// The URL that is requested, when `upgrade-insecure-requests` changed it.
    pub upgraded_url: Option<Url>,
    /// The policies' decisions in the order the browser makes them: one per
    /// policy, except where Chromium checks in steps (eval under Trusted
    /// Types, see [`Page::check_eval`]; `fetch()`, frames and `<object>`
    /// documents with `upgrade-insecure-requests`, see [`Page::check_fetch`],
    /// [`Page::check_request`], [`Page::check_object_document`]).
    pub policies: Vec<PolicyVerdict>,
}

impl Verdict {
    /// The policies that do not allow it (blocking or reporting).
    pub fn violations(&self) -> impl Iterator<Item = &PolicyVerdict> {
        self.policies.iter().filter(|p| p.is_violation())
    }
}

/// A protected document: its URL and its policies.
#[derive(Clone, Debug)]
pub struct Page {
    /// The document's URL.
    pub url: Url,
    /// The origin `'self'` stands for.
    pub self_origin: SelfOrigin,
    /// All policies, enforced and report-only, headers before `<meta>`.
    pub policies: Vec<Policy>,
}

impl Page {
    /// A document at `url` with no policy yet.
    pub fn new(url: Url) -> Page {
        Page { self_origin: SelfOrigin::of(&url), url, policies: Vec::new() }
    }

    /// Add a `Content-Security-Policy` header value.
    pub fn header(mut self, value: &str) -> Page {
        self.policies.extend(parse_header(value, Disposition::Enforce));
        self
    }

    /// Add a `Content-Security-Policy-Report-Only` header value.
    pub fn report_only(mut self, value: &str) -> Page {
        self.policies.extend(parse_header(value, Disposition::Report));
        self
    }

    /// Add a `<meta http-equiv="Content-Security-Policy">` content.
    pub fn meta(mut self, content: &str) -> Page {
        self.policies.extend(parse_meta(content));
        self
    }

    /// Make `'self'` match nothing (a sandboxed document without
    /// `allow-same-origin`).
    pub fn opaque(mut self) -> Page {
        self.self_origin = SelfOrigin::opaque();
        self
    }

    fn upgrade(&self, d: Destination, url: &Url) -> Option<Url> {
        if matches!(d, Destination::BaseUri | Destination::FormAction) {
            return None;
        }
        let on = self.policies.iter().any(|p| p.disposition == Disposition::Enforce && p.upgrades_insecure_requests());
        let to = match url.scheme() {
            "http" => "https",
            "ws" => "wss",
            _ => return None,
        };
        if !on || is_potentially_trustworthy(url) {
            return None;
        }
        let port = match url.port() {
            Some(p) => alloc::format!(":{p}"),
            None => String::new(),
        };
        let q = url.query().map(|q| alloc::format!("?{q}")).unwrap_or_default();
        Url::parse(&alloc::format!("{to}://{}{port}{}{q}", url.host().unwrap_or(""), url.path())).ok()
    }

    /// Check a request.
    ///
    /// Chromium checks a request against different URLs depending on the
    /// policy, and this follows it. Where `upgrade-insecure-requests` changes
    /// the URL:
    ///
    /// - subresources (scripts, styles, images, fonts, `<object>` images,
    ///   workers, `XMLHttpRequest`, `EventSource`): report-only policies see
    ///   the URL as written, enforced policies the upgraded URL;
    /// - `<audio>`/`<video>` (media) are checked like `fetch()`, see
    ///   [`Page::check_fetch`]: first every policy on the URL as written,
    ///   then the enforced policies on the upgraded URL;
    /// - WebSocket handshakes (`ws:`/`wss:` connect): every policy sees the
    ///   upgraded URL;
    /// - frame navigations: report-only policies see the URL as written,
    ///   enforced policies the upgraded URL, and when the navigation goes
    ///   ahead the report-only policies are checked again on the upgraded URL.
    ///
    /// Each [`PolicyVerdict`] says which URL it is about
    /// ([`PolicyVerdict::upgraded`]). For `fetch()` and `sendBeacon()` use
    /// [`Page::check_fetch`], for an `<object>` or `<embed>` that shows a
    /// document [`Page::check_object_document`].
    pub fn check_request(&self, req: &Request) -> Verdict {
        if req.destination == Destination::Media && !req.redirected {
            return self.check_twice(req);
        }
        let upgraded = self.upgrade(req.destination, req.url);
        let mut out = Vec::new();
        self.request_checks(req, upgraded.as_ref(), &mut out);
        finish(out, upgraded)
    }

    /// Check a `fetch()` or `navigator.sendBeacon()` request (`connect-src`).
    ///
    /// Chromium checks these twice: first every policy against the URL as
    /// written (before `upgrade-insecure-requests`), which can block the
    /// request outright; then, if the upgrade changed the URL, the enforced
    /// policies again against the upgraded URL. So `connect-src
    /// https://api.example` blocks `fetch("http://api.example/")` even with
    /// `upgrade-insecure-requests`, which `XMLHttpRequest` and WebSocket
    /// would be allowed. A redirect target (`redirected`) is checked like any
    /// other request ([`Page::check_request`]). Media elements are checked
    /// the same way (`check_request` does it for [`Destination::Media`]).
    pub fn check_fetch(&self, req: &Request) -> Verdict {
        if req.redirected {
            return self.check_request(req);
        }
        self.check_twice(req)
    }

    /// Every policy on the URL as written, then, if nothing blocked and the
    /// upgrade changed the URL, the enforced policies on the upgraded URL.
    fn check_twice(&self, req: &Request) -> Verdict {
        let upgraded = self.upgrade(req.destination, req.url);
        let mut out: Vec<PolicyVerdict> =
            self.policies.iter().enumerate().map(|(i, p)| self.check_one(i, p, req, req.url, false)).collect();
        if let Some(u) = &upgraded {
            if !out.iter().any(PolicyVerdict::blocks) {
                for (i, p) in self.policies.iter().enumerate() {
                    if p.disposition == Disposition::Enforce {
                        out.push(self.check_one(i, p, req, u, true));
                    }
                }
            }
        }
        finish(out, upgraded)
    }

    /// Check an `<object>` or `<embed>` that shows a document (HTML, SVG,
    /// plain text, a `data:` URL that is not an image) rather than an image.
    ///
    /// Chromium first checks `object-src` against the URL as written (every
    /// policy, no upgrade). If that allows it, the document loads in a nested
    /// frame, which is checked like an `<iframe>`: `frame-src` (falling back
    /// to `child-src` and `default-src`), after `upgrade-insecure-requests`.
    /// After a redirect (`redirected`) only the frame is checked again.
    /// [`Verdict::policies`] holds the `object-src` decisions, then the
    /// frame's ([`PolicyVerdict::effective`] tells them apart).
    pub fn check_object_document(&self, req: &Request) -> Verdict {
        let frame = Request { destination: Destination::Frame, ..req.clone() };
        let upgraded = self.upgrade(Destination::Frame, req.url);
        let mut out = Vec::new();
        if !req.redirected {
            let object = Request { destination: Destination::Object, ..req.clone() };
            out.extend(self.policies.iter().enumerate().map(|(i, p)| self.check_one(i, p, &object, req.url, false)));
            if out.iter().any(PolicyVerdict::blocks) {
                return finish(out, upgraded);
            }
        }
        self.request_checks(&frame, upgraded.as_ref(), &mut out);
        finish(out, upgraded)
    }

    /// The checks of [`Page::check_request`], appended to `out`.
    fn request_checks(&self, req: &Request, upgraded: Option<&Url>, out: &mut Vec<PolicyVerdict>) {
        let websocket = req.destination == Destination::Connect && matches!(req.url.scheme(), "ws" | "wss");
        let start = out.len();
        for (i, p) in self.policies.iter().enumerate() {
            match upgraded {
                Some(u) if websocket || p.disposition == Disposition::Enforce => {
                    out.push(self.check_one(i, p, req, u, true))
                }
                _ => out.push(self.check_one(i, p, req, req.url, false)),
            }
        }
        // A frame navigation that goes ahead is checked again (when the
        // response arrives); report-only policies then see the upgraded URL.
        if let Some(u) = upgraded {
            if req.destination.matcher() == Matcher::Browser && !out[start..].iter().any(PolicyVerdict::blocks) {
                for (i, p) in self.policies.iter().enumerate() {
                    if p.disposition == Disposition::Report {
                        out.push(self.check_one(i, p, req, u, true));
                    }
                }
            }
        }
    }

    /// One policy's decision on `url`.
    fn check_one(&self, i: usize, p: &Policy, req: &Request, url: &Url, upgraded: bool) -> PolicyVerdict {
        let (directive, reason) = if req.destination.matcher() == Matcher::Browser && url.scheme() == "about" {
            // about:blank frames commit in the renderer without a
            // request, and without a frame-src check.
            (p.operative(req.destination.effective_directive()).map(|o| o.0), Reason::AboutUrl)
        } else if req.destination.matcher() == Matcher::Browser {
            self.navigation_check(p, req.destination.effective_directive(), url, req.redirected)
        } else {
            self.renderer_check(p, req, url)
        };
        PolicyVerdict {
            policy: i,
            disposition: p.disposition,
            effective: req.destination.effective_directive(),
            directive,
            reason,
            upgraded,
        }
    }

    fn reason_for(&self, list: &SourceList, m: Option<Match>) -> Reason {
        match m {
            None => Reason::NoMatch,
            Some(Match::Star) => Reason::Star,
            Some(Match::SelfKeyword) => Reason::SelfKeyword,
            Some(Match::Source(i)) => Reason::Source(list.sources[i].text.clone()),
        }
    }

    /// The network service's `CheckContentSecurityPolicy`.
    fn navigation_check(
        &self,
        p: &Policy,
        effective: DirectiveName,
        url: &Url,
        redirected: bool,
    ) -> (Option<DirectiveName>, Reason) {
        match p.operative(effective) {
            None => (None, Reason::NoDirective),
            Some((d, list)) => {
                let m = list_allows(Matcher::Browser, list, &self.self_origin, url, redirected);
                (Some(d), self.reason_for(list, m))
            }
        }
    }

    /// Blink's `CSPDirectiveListAllowFromSource`.
    fn renderer_check(&self, p: &Policy, req: &Request, url: &Url) -> (Option<DirectiveName>, Reason) {
        let ty = req.destination.effective_directive();
        if ty == DirectiveName::ObjectSrc && url.scheme() == "about" {
            return (p.operative(ty).map(|o| o.0), Reason::AboutUrl);
        }
        if ty == DirectiveName::WorkerSrc {
            if let Some((d, list)) = p.operative(ty) {
                if list.allow_dynamic {
                    return (Some(d), Reason::StrictDynamicWorker);
                }
            }
        }
        let Some((d, list)) = p.operative(ty) else { return (None, Reason::NoDirective) };
        let nonce = req.nonce.trim_matches(crate::source::is_csp_ws);
        if matches!(ty, DirectiveName::ScriptSrcElem | DirectiveName::StyleSrcElem)
            && !nonce.is_empty()
            && list.nonces.iter().any(|n| n == nonce)
        {
            return (Some(d), Reason::Nonce);
        }
        if ty == DirectiveName::ScriptSrcElem {
            if !req.parser_inserted && list.allow_dynamic {
                return (Some(d), Reason::StrictDynamic);
            }
            if integrity_all_present(list, req.integrity) {
                return (Some(d), Reason::Integrity);
            }
        }
        let m = list_allows(Matcher::Renderer, list, &self.self_origin, url, req.redirected);
        let dynamic_applies =
            matches!(ty, DirectiveName::ScriptSrcElem | DirectiveName::WorkerSrc) && list.allow_dynamic;
        match m {
            Some(m) if dynamic_applies => {
                let what = match m {
                    Match::Star => "*".to_string(),
                    Match::SelfKeyword => "'self'".to_string(),
                    Match::Source(i) => list.sources[i].text.clone(),
                };
                (Some(d), Reason::StrictDynamicIgnoresHosts(what))
            }
            m => (Some(d), self.reason_for(list, m)),
        }
    }

    /// Check inline code.
    pub fn check_inline(&self, inline: &Inline) -> Verdict {
        let ty = inline.kind.effective_directive();
        let policies = self
            .policies
            .iter()
            .enumerate()
            .map(|(i, p)| {
                let (directive, reason) = inline_check(p, inline);
                PolicyVerdict {
                    policy: i,
                    disposition: p.disposition,
                    effective: ty,
                    directive,
                    reason,
                    upgraded: false,
                }
            })
            .collect();
        finish(policies, None)
    }

    /// Check `eval()` or WebAssembly compilation.
    ///
    /// For [`EvalKind::Eval`] Trusted Types come first: every policy with
    /// `require-trusted-types-for 'script'` reports a violation of that
    /// directive, and when one of them is enforced the string is rejected
    /// before `script-src` is consulted. Only after that (or for
    /// [`EvalKind::TrustedScript`]) does `script-src` decide.
    pub fn check_eval(&self, kind: EvalKind) -> Verdict {
        let requires_tt = |p: &Policy| {
            p.get(DirectiveName::RequireTrustedTypesFor).is_some_and(
                |d| matches!(&d.value, crate::policy::Value::Tokens(t) if t.iter().any(|x| x == "'script'")),
            )
        };
        let tt_enforced = self.policies.iter().any(|p| p.disposition == Disposition::Enforce && requires_tt(p));
        let mut policies = Vec::new();
        if kind == EvalKind::Eval {
            for (i, p) in self.policies.iter().enumerate() {
                if requires_tt(p) {
                    policies.push(PolicyVerdict {
                        policy: i,
                        disposition: p.disposition,
                        effective: DirectiveName::RequireTrustedTypesFor,
                        directive: Some(DirectiveName::RequireTrustedTypesFor),
                        reason: Reason::TrustedTypesSink,
                        upgraded: false,
                    });
                }
            }
            if tt_enforced {
                return finish(policies, None);
            }
        }
        for (i, p) in self.policies.iter().enumerate() {
            let op = p.operative(DirectiveName::ScriptSrc);
            let reason = match (kind, op) {
                (_, None) => Reason::NoDirective,
                (EvalKind::Wasm, Some((_, l))) if l.allow_eval || l.allow_wasm_unsafe_eval => Reason::UnsafeEval,
                (EvalKind::Wasm, Some(_)) => Reason::WasmBlocked,
                (_, Some((_, l))) if tt_enforced && l.allow_trusted_types_eval => Reason::TrustedTypesEval,
                (_, Some((_, l))) if l.allow_eval => Reason::UnsafeEval,
                (_, Some(_)) => Reason::EvalBlocked,
            };
            policies.push(PolicyVerdict {
                policy: i,
                disposition: p.disposition,
                effective: DirectiveName::ScriptSrc,
                directive: op.map(|o| o.0),
                reason,
                upgraded: false,
            });
        }
        finish(policies, None)
    }

    /// Check whether this document may be embedded by `ancestors` (parent
    /// first, then its parent, up to the top). The browser checks each
    /// ancestor's origin against `frame-ancestors`; `<meta>` cannot deliver it.
    pub fn check_frame_ancestors(&self, ancestors: &[Url]) -> Verdict {
        let policies = self
            .policies
            .iter()
            .enumerate()
            .map(|(i, p)| {
                let mut out = (None, Reason::NoDirective);
                for a in ancestors {
                    let origin = Url::parse(&a.origin()).unwrap_or_else(|_| a.clone());
                    out = self.navigation_check(p, DirectiveName::FrameAncestors, &origin, false);
                    if out.1.is_violation() {
                        break;
                    }
                }
                PolicyVerdict {
                    policy: i,
                    disposition: p.disposition,
                    effective: DirectiveName::FrameAncestors,
                    directive: out.0,
                    reason: out.1,
                    upgraded: false,
                }
            })
            .collect();
        finish(policies, None)
    }
}

fn finish(policies: Vec<PolicyVerdict>, upgraded_url: Option<Url>) -> Verdict {
    let allowed = !policies.iter().any(PolicyVerdict::blocks);
    Verdict { allowed, upgraded_url, policies }
}

/// Hosts Chromium does not upgrade: `localhost` names and loopback addresses.
fn is_potentially_trustworthy(url: &Url) -> bool {
    let h = url.host().unwrap_or("");
    h == "localhost" || h.ends_with(".localhost") || h.starts_with("127.") || h == "[::1]"
}

/// Blink's `AreAllMatchingIntegrityChecksPresent`: the `integrity` attribute
/// names at least one hash and every one of them is in the list.
fn integrity_all_present(list: &SourceList, integrity: &str) -> bool {
    let mut any = false;
    for token in integrity.split(crate::source::is_csp_ws).filter(|t| !t.is_empty()) {
        let token = token.split('?').next().unwrap_or("");
        let Some((alg, digest)) = parse_sri_token(token) else { continue };
        any = true;
        if !list.hashes.iter().any(|h| h.algorithm == alg && h.digest == digest) {
            return false;
        }
    }
    any
}

fn parse_sri_token(t: &str) -> Option<(Algorithm, Vec<u8>)> {
    let lower = t.to_ascii_lowercase();
    if !(lower.starts_with("sha256-") || lower.starts_with("sha384-") || lower.starts_with("sha512-")) {
        return None;
    }
    parse_unquoted_hash(t)
}

/// Blink's `CSPSourceListAllowAllInline`.
fn allow_all_inline(directive: DirectiveName, kind: InlineKind, list: &SourceList) -> bool {
    if !directive.is_script_directive() && !directive.is_style_directive() {
        return false;
    }
    let allow = list.allow_inline || (kind == InlineKind::SpeculationRules && list.allow_inline_speculation_rules);
    allow && !list.has_nonce_or_hash() && (!directive.is_script_directive() || !list.allow_dynamic)
}

fn content_hash_in(list: &SourceList, content: &str) -> Option<String> {
    list.hashes.iter().find_map(|h| {
        let d = h.algorithm.digest(content.as_bytes())?;
        (d == h.digest).then(|| h.text.clone())
    })
}

/// `ContentSecurityPolicy::AllowInline` for one policy: the hash check, then
/// `CSPDirectiveListAllowInline`.
fn inline_check(p: &Policy, inline: &Inline) -> (Option<DirectiveName>, Reason) {
    let ty = inline.kind.effective_directive();
    let Some((d, list)) = p.operative(ty) else { return (None, Reason::NoDirective) };
    let hash = content_hash_in(list, inline.content);
    if let Some(h) = &hash {
        if !inline.kind.needs_unsafe_hashes() || list.allow_unsafe_hashes {
            return (Some(d), Reason::Hash(h.clone()));
        }
    }
    let nonce = inline.nonce.trim_matches(crate::source::is_csp_ws);
    if inline.kind.takes_nonce() && !nonce.is_empty() && list.nonces.iter().any(|n| n == nonce) {
        return (Some(d), Reason::Nonce);
    }
    if matches!(inline.kind, InlineKind::Script | InlineKind::SpeculationRules) && !inline.parser_inserted {
        // CSPDirectiveListAllowDynamic consults the script-src-elem chain.
        if p.operative(DirectiveName::ScriptSrcElem).is_none_or(|(_, l)| l.allow_dynamic) {
            return (Some(d), Reason::StrictDynamic);
        }
    }
    if allow_all_inline(d, inline.kind, list) {
        return (Some(d), Reason::UnsafeInline);
    }
    let unsafe_inline_ignored = list.allow_inline;
    let _ = inline.kind.is_script();
    (
        Some(d),
        Reason::InlineBlocked {
            unsafe_inline_ignored,
            hash_needs_unsafe_hashes: hash.is_some() && inline.kind.needs_unsafe_hashes(),
        },
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn page(csp: &str) -> Page {
        Page::new(Url::parse("https://a.test/app").unwrap()).header(csp)
    }

    fn script(p: &Page, url: &str) -> Verdict {
        let u = Url::parse(url).unwrap();
        p.check_request(&Request::new(Destination::Script, &u))
    }

    #[test]
    fn fallback_and_strict_dynamic() {
        let p = page("default-src 'self'");
        let v = script(&p, "https://cdn.test/x.js");
        assert!(!v.allowed);
        assert_eq!(v.policies[0].directive, Some(DirectiveName::DefaultSrc));
        assert_eq!(v.policies[0].effective, DirectiveName::ScriptSrcElem);
        let p = page("script-src 'nonce-r4nd' 'strict-dynamic' https://cdn.test");
        let v = script(&p, "https://cdn.test/x.js");
        assert_eq!(v.policies[0].reason, Reason::StrictDynamicIgnoresHosts("https://cdn.test".into()));
        let u = Url::parse("https://cdn.test/x.js").unwrap();
        let mut r = Request::new(Destination::Script, &u);
        r.parser_inserted = false;
        assert!(p.check_request(&r).allowed);
        r.parser_inserted = true;
        r.nonce = "r4nd";
        assert!(p.check_request(&r).allowed);
    }

    #[test]
    fn inline_rules() {
        let p = page("script-src 'unsafe-inline' 'nonce-abc'; style-src 'unsafe-inline' 'strict-dynamic'");
        let v = p.check_inline(&Inline::new(InlineKind::Script, "x"));
        assert_eq!(
            v.policies[0].reason,
            Reason::InlineBlocked { unsafe_inline_ignored: true, hash_needs_unsafe_hashes: false }
        );
        assert!(p.check_inline(&Inline::new(InlineKind::Style, "x")).allowed);
        let p = page("default-src 'unsafe-inline' 'strict-dynamic'");
        assert!(!p.check_inline(&Inline::new(InlineKind::Style, "x")).allowed);
        let h = crate::hash::source_expression(Algorithm::Sha256, "f()").unwrap();
        let p = page(&alloc::format!("script-src {h}"));
        assert!(p.check_inline(&Inline::new(InlineKind::Script, "f()")).allowed);
        let v = p.check_inline(&Inline::new(InlineKind::ScriptAttribute, "f()"));
        assert_eq!(
            v.policies[0].reason,
            Reason::InlineBlocked { unsafe_inline_ignored: false, hash_needs_unsafe_hashes: true }
        );
        let p = page(&alloc::format!("script-src 'unsafe-hashes' {h}"));
        assert!(p.check_inline(&Inline::new(InlineKind::ScriptAttribute, "f()")).allowed);
    }

    #[test]
    fn report_only_and_multiple() {
        let p = page("img-src *").report_only("img-src 'none'").header("img-src https:, img-src a.test");
        let u = Url::parse("https://b.test/i.png").unwrap();
        let v = p.check_request(&Request::new(Destination::Image, &u));
        assert!(!v.allowed);
        let bad: Vec<_> = v.violations().map(|x| (x.policy, x.disposition)).collect();
        assert_eq!(bad, [(1, Disposition::Report), (3, Disposition::Enforce)]);
    }

    #[test]
    fn eval_and_workers() {
        let p = page("script-src 'self'");
        assert!(!p.check_eval(EvalKind::Eval).allowed);
        let p = page("default-src 'wasm-unsafe-eval'");
        assert!(p.check_eval(EvalKind::Wasm).allowed);
        assert!(!p.check_eval(EvalKind::Eval).allowed);
        let p = page("script-src 'strict-dynamic'");
        let u = Url::parse("https://evil.test/w.js").unwrap();
        assert!(p.check_request(&Request::new(Destination::Worker, &u)).allowed);
    }

    #[test]
    fn upgrade_insecure() {
        let p = page("upgrade-insecure-requests; img-src https://b.test");
        let u = Url::parse("http://b.test/i.png").unwrap();
        let v = p.check_request(&Request::new(Destination::Image, &u));
        assert!(v.allowed);
        assert_eq!(v.upgraded_url.unwrap().to_string(), "https://b.test/i.png");
    }

    #[test]
    fn report_only_sees_the_url_as_written() {
        let p = Page::new(Url::parse("http://a.test/").unwrap())
            .header("upgrade-insecure-requests")
            .report_only("img-src https://b.test");
        let u = Url::parse("http://b.test/i.png").unwrap();
        let v = p.check_request(&Request::new(Destination::Image, &u));
        assert!(v.allowed);
        let r = &v.policies[1];
        assert!(r.is_violation() && !r.upgraded);
        assert!(v.policies[0].upgraded);
        // A WebSocket handshake is checked once, after the upgrade.
        let p = Page::new(Url::parse("http://a.test/").unwrap())
            .header("upgrade-insecure-requests")
            .report_only("connect-src wss://b.test");
        let u = Url::parse("ws://b.test/s").unwrap();
        let v = p.check_request(&Request::new(Destination::Connect, &u));
        assert!(v.violations().next().is_none());
    }

    #[test]
    fn fetch_checks_before_and_after_the_upgrade() {
        let p = page("connect-src https://b.test; upgrade-insecure-requests");
        let u = Url::parse("http://b.test/x").unwrap();
        let req = Request::new(Destination::Connect, &u);
        assert!(p.check_request(&req).allowed); // XMLHttpRequest
        let v = p.check_fetch(&req);
        assert!(!v.allowed);
        assert_eq!(v.policies.len(), 1);
        let p = Page::new(Url::parse("http://a.test:8000/").unwrap())
            .header("upgrade-insecure-requests; connect-src http://b.test:8000");
        let u = Url::parse("http://b.test:8000/x").unwrap();
        let v = p.check_fetch(&Request::new(Destination::Connect, &u));
        assert!(!v.allowed);
        assert!(!v.policies[0].is_violation() && v.policies[1].blocks() && v.policies[1].upgraded);
    }

    #[test]
    fn media_is_checked_like_fetch() {
        let p = Page::new(Url::parse("http://a.test/").unwrap())
            .header("media-src https://b.test; upgrade-insecure-requests");
        let u = Url::parse("http://b.test/v.mp4").unwrap();
        let v = p.check_request(&Request::new(Destination::Media, &u));
        assert!(!v.allowed && !v.policies[0].upgraded);
    }

    #[test]
    fn object_documents_are_framed() {
        let p = page("object-src data:; default-src 'none'");
        let u = Url::parse("data:text/html,x").unwrap();
        let req = Request::new(Destination::Object, &u);
        assert!(p.check_request(&req).allowed);
        let v = p.check_object_document(&req);
        assert!(!v.allowed);
        assert_eq!(v.policies[0].effective, DirectiveName::ObjectSrc);
        assert_eq!(v.policies[1].effective, DirectiveName::FrameSrc);
        assert_eq!(v.policies[1].directive, Some(DirectiveName::DefaultSrc));
        // object-src sees the URL as written, frame-src the upgraded one.
        let p = page("upgrade-insecure-requests; object-src https://b.test; frame-src https://b.test");
        let u = Url::parse("http://b.test/o").unwrap();
        let v = p.check_object_document(&Request::new(Destination::Object, &u));
        assert!(!v.allowed && v.policies.len() == 1);
        let p = page("upgrade-insecure-requests; object-src http://b.test; frame-src https://b.test");
        let v = p.check_object_document(&Request::new(Destination::Object, &u));
        assert!(v.allowed && v.policies.len() == 2 && v.policies[1].upgraded);
    }

    #[test]
    fn nonceable() {
        assert!(is_nonceable(&[("src", "/a.js"), ("nonce", "x")], false));
        assert!(!is_nonceable(&[("src", "/a.js"), ("x", "<SCRIPT ")], false));
        assert!(!is_nonceable(&[], true));
    }
}
