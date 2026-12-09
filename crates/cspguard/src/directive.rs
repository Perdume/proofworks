//! Directive names Chromium recognizes, and the fallback chains between them.

/// A directive Chromium 158 recognizes. Every other name is ignored with a
/// console message ("Unrecognized Content-Security-Policy directive").
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[allow(missing_docs)]
pub enum DirectiveName {
    BaseUri,
    BlockAllMixedContent,
    ChildSrc,
    ConnectSrc,
    DefaultSrc,
    FencedFrameSrc,
    FontSrc,
    FormAction,
    FrameAncestors,
    FrameSrc,
    ImgSrc,
    ManifestSrc,
    MediaSrc,
    ObjectSrc,
    ReportTo,
    ReportUri,
    RequireTrustedTypesFor,
    Sandbox,
    ScriptSrc,
    ScriptSrcAttr,
    ScriptSrcElem,
    StyleSrc,
    StyleSrcAttr,
    StyleSrcElem,
    TrustedTypes,
    UpgradeInsecureRequests,
    WorkerSrc,
}

use DirectiveName::*;

impl DirectiveName {
    /// Every recognized directive, in name order.
    pub const ALL: [DirectiveName; 27] = [
        BaseUri,
        BlockAllMixedContent,
        ChildSrc,
        ConnectSrc,
        DefaultSrc,
        FencedFrameSrc,
        FontSrc,
        FormAction,
        FrameAncestors,
        FrameSrc,
        ImgSrc,
        ManifestSrc,
        MediaSrc,
        ObjectSrc,
        ReportTo,
        ReportUri,
        RequireTrustedTypesFor,
        Sandbox,
        ScriptSrc,
        ScriptSrcAttr,
        ScriptSrcElem,
        StyleSrc,
        StyleSrcAttr,
        StyleSrcElem,
        TrustedTypes,
        UpgradeInsecureRequests,
        WorkerSrc,
    ];

    /// The directive's name as written in a policy.
    pub fn as_str(self) -> &'static str {
        match self {
            BaseUri => "base-uri",
            BlockAllMixedContent => "block-all-mixed-content",
            ChildSrc => "child-src",
            ConnectSrc => "connect-src",
            DefaultSrc => "default-src",
            FencedFrameSrc => "fenced-frame-src",
            FontSrc => "font-src",
            FormAction => "form-action",
            FrameAncestors => "frame-ancestors",
            FrameSrc => "frame-src",
            ImgSrc => "img-src",
            ManifestSrc => "manifest-src",
            MediaSrc => "media-src",
            ObjectSrc => "object-src",
            ReportTo => "report-to",
            ReportUri => "report-uri",
            RequireTrustedTypesFor => "require-trusted-types-for",
            Sandbox => "sandbox",
            ScriptSrc => "script-src",
            ScriptSrcAttr => "script-src-attr",
            ScriptSrcElem => "script-src-elem",
            StyleSrc => "style-src",
            StyleSrcAttr => "style-src-attr",
            StyleSrcElem => "style-src-elem",
            TrustedTypes => "trusted-types",
            UpgradeInsecureRequests => "upgrade-insecure-requests",
            WorkerSrc => "worker-src",
        }
    }

    /// Look a name up, ASCII case-insensitively.
    pub fn parse(name: &str) -> Option<DirectiveName> {
        DirectiveName::ALL.iter().copied().find(|d| d.as_str().eq_ignore_ascii_case(name))
    }

    /// Whether the value is a source list (`'self' https://cdn.example ...`).
    pub fn takes_source_list(self) -> bool {
        matches!(
            self,
            BaseUri
                | ChildSrc
                | ConnectSrc
                | DefaultSrc
                | FencedFrameSrc
                | FontSrc
                | FormAction
                | FrameAncestors
                | FrameSrc
                | ImgSrc
                | ManifestSrc
                | MediaSrc
                | ObjectSrc
                | ScriptSrc
                | ScriptSrcAttr
                | ScriptSrcElem
                | StyleSrc
                | StyleSrcAttr
                | StyleSrcElem
                | WorkerSrc
        )
    }

    /// Fetch directives: the ones `default-src` stands in for.
    pub fn is_fetch_directive(self) -> bool {
        matches!(
            self,
            ChildSrc
                | ConnectSrc
                | DefaultSrc
                | FencedFrameSrc
                | FontSrc
                | FrameSrc
                | ImgSrc
                | ManifestSrc
                | MediaSrc
                | ObjectSrc
                | ScriptSrc
                | ScriptSrcAttr
                | ScriptSrcElem
                | StyleSrc
                | StyleSrcAttr
                | StyleSrcElem
                | WorkerSrc
        )
    }

    /// Chromium's `IsScriptDirective`: the directives whose `'strict-dynamic'`
    /// turns off `'unsafe-inline'`. It includes `default-src`, so
    /// `default-src 'unsafe-inline' 'strict-dynamic'` also blocks inline styles
    /// that fall back to it (CSP3 limits `'strict-dynamic'` to scripts).
    pub fn is_script_directive(self) -> bool {
        matches!(self, ScriptSrc | ScriptSrcAttr | ScriptSrcElem | DefaultSrc)
    }

    /// Chromium's `IsStyleDirective`.
    pub fn is_style_directive(self) -> bool {
        matches!(self, StyleSrc | StyleSrcAttr | StyleSrcElem | DefaultSrc)
    }

    /// The next directive to consult when this one is absent, for a check whose
    /// effective directive is `original` (Chromium's `CSPFallbackDirective`).
    /// `child-src` falls back to `script-src` for workers and to `default-src`
    /// for frames.
    pub fn fallback(self, original: DirectiveName) -> Option<DirectiveName> {
        match self {
            ConnectSrc | FontSrc | ImgSrc | ManifestSrc | MediaSrc | ObjectSrc | ScriptSrc | StyleSrc => {
                Some(DefaultSrc)
            }
            ScriptSrcAttr | ScriptSrcElem => Some(ScriptSrc),
            StyleSrcAttr | StyleSrcElem => Some(StyleSrc),
            FencedFrameSrc => Some(FrameSrc),
            FrameSrc | WorkerSrc => Some(ChildSrc),
            ChildSrc => Some(if original == WorkerSrc { ScriptSrc } else { DefaultSrc }),
            _ => None,
        }
    }

    /// The fallback chain for an effective directive, itself first.
    pub fn fallback_chain(self) -> impl Iterator<Item = DirectiveName> {
        let original = self;
        core::iter::successors(Some(self), move |d| d.fallback(original))
    }

    /// Chromium drops these when they arrive in a `<meta>` element.
    pub fn supported_in_meta(self) -> bool {
        !matches!(self, FrameAncestors | ReportUri | Sandbox)
    }

    /// Chromium drops these from report-only policies.
    pub fn supported_in_report_only(self) -> bool {
        !matches!(self, Sandbox | UpgradeInsecureRequests)
    }
}

/// Names Chromium explains instead of just calling them unrecognized, and other
/// retired names worth a specific message.
pub fn retired_name_note(name: &str) -> Option<&'static str> {
    let n = name.to_ascii_lowercase();
    Some(match n.as_str() {
        "allow" => "'allow' was replaced by 'default-src'",
        "options" => "'options' was replaced by 'unsafe-inline' and 'unsafe-eval' in script-src and style-src",
        "policy-uri" => "'policy-uri' was removed from the specification",
        "plugin-types" => "'plugin-types' was removed; use object-src 'none' to block plugins",
        "prefetch-src" => "'prefetch-src' was removed; prefetches are checked against default-src",
        "navigate-to" => "'navigate-to' was removed from the specification and never shipped",
        "referrer" => "'referrer' was removed; use the Referrer-Policy header",
        "reflected-xss" => "'reflected-xss' was removed; it never had an effect in Chromium",
        "disown-opener" => "'disown-opener' was removed; use Cross-Origin-Opener-Policy",
        "require-sri-for" => "'require-sri-for' was removed and is not supported",
        "webrtc" => "'webrtc' is in CSP3 but Chromium does not implement it",
        "script-src-v2" => "'script-src-v2' is an experiment behind a Chromium flag",
        _ => return None,
    })
}
