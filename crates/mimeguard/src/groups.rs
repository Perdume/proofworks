//! WHATWG MIME Sniffing §4.6 MIME type groups, and "minimize a supported
//! MIME type". <https://mimesniff.spec.whatwg.org/#mime-type-groups>

use crate::whatwg::MimeType;
use alloc::string::String;

const JAVASCRIPT: [&str; 16] = [
    "application/ecmascript",
    "application/javascript",
    "application/x-ecmascript",
    "application/x-javascript",
    "text/ecmascript",
    "text/javascript",
    "text/javascript1.0",
    "text/javascript1.1",
    "text/javascript1.2",
    "text/javascript1.3",
    "text/javascript1.4",
    "text/javascript1.5",
    "text/jscript",
    "text/livescript",
    "text/x-ecmascript",
    "text/x-javascript",
];

const FONT: [&str; 7] = [
    "application/font-cff",
    "application/font-off",
    "application/font-sfnt",
    "application/font-ttf",
    "application/font-woff",
    "application/vnd.ms-fontobject",
    "application/vnd.ms-opentype",
];

/// "JavaScript MIME type essence match": `s` is an ASCII case-insensitive
/// match for a JavaScript MIME type essence.
pub fn is_javascript_essence(s: &str) -> bool {
    JAVASCRIPT.iter().any(|e| e.eq_ignore_ascii_case(s))
}

/// Type is `image`.
pub fn is_image(m: &MimeType) -> bool {
    m.type_() == "image"
}

/// Type is `audio` or `video`, or essence `application/ogg`.
pub fn is_audio_or_video(m: &MimeType) -> bool {
    matches!(m.type_(), "audio" | "video") || m.is("application/ogg")
}

/// Type is `font`, or one of the legacy `application/font-*` essences.
pub fn is_font(m: &MimeType) -> bool {
    m.type_() == "font" || FONT.iter().any(|e| m.is(e))
}

/// Subtype ends in `+zip`, or essence `application/zip`.
pub fn is_zip_based(m: &MimeType) -> bool {
    m.subtype().ends_with("+zip") || m.is("application/zip")
}

/// Essence is `application/x-rar-compressed`, `application/zip` or `application/x-gzip`.
pub fn is_archive(m: &MimeType) -> bool {
    m.is("application/x-rar-compressed") || m.is("application/zip") || m.is("application/x-gzip")
}

/// Subtype ends in `+xml`, or essence `text/xml` or `application/xml`.
pub fn is_xml(m: &MimeType) -> bool {
    m.subtype().ends_with("+xml") || m.is("text/xml") || m.is("application/xml")
}

/// Essence `text/html`.
pub fn is_html(m: &MimeType) -> bool {
    m.is("text/html")
}

/// XML, HTML, or essence `application/pdf`: types a browser may run script in.
pub fn is_scriptable(m: &MimeType) -> bool {
    is_xml(m) || is_html(m) || m.is("application/pdf")
}

/// Essence is a JavaScript MIME type essence.
pub fn is_javascript(m: &MimeType) -> bool {
    JAVASCRIPT.iter().any(|e| m.is(e))
}

/// Subtype ends in `+json`, or essence `application/json` or `text/json`.
pub fn is_json(m: &MimeType) -> bool {
    m.subtype().ends_with("+json") || m.is("application/json") || m.is("text/json")
}

/// "Minimize a supported MIME type". `supported` answers the spec's
/// "supported by the user agent" for essences outside the fixed groups.
/// The empty string means "not supported".
pub fn minimize(m: &MimeType, supported: impl Fn(&MimeType) -> bool) -> String {
    if is_javascript(m) {
        String::from("text/javascript")
    } else if is_json(m) {
        String::from("application/json")
    } else if m.is("image/svg+xml") {
        String::from("image/svg+xml")
    } else if is_xml(m) {
        String::from("application/xml")
    } else if supported(m) {
        m.essence()
    } else {
        String::new()
    }
}
