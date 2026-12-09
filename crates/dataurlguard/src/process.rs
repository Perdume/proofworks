//! The data: URL processor (Fetch Standard).

use alloc::string::String;
use alloc::vec::Vec;

use crate::base64;
use crate::mime::MimeType;
use crate::percent;
use crate::url::{self, Url, UrlError};

/// What a browser decodes from a data: URL.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DataUrl {
    /// The MIME type record; serialize it with `to_string()`.
    pub mime_type: MimeType,
    /// The decoded body bytes.
    pub body: Vec<u8>,
    /// Whether the `;base64` marker was recognised (and the body base64-decoded).
    pub base64: bool,
}

/// Why a string is not a data: URL that a browser would load.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    /// The scheme is not `data` (or there is no scheme).
    NotDataUrl,
    /// The URL parser returns failure (for example `data://a:b/,x`).
    Url(UrlError),
    /// No `,` before the end of the URL (fragment excluded).
    NoComma,
    /// The `;base64` marker is present and the body is not forgiving-base64.
    Base64,
}

impl core::fmt::Display for Error {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Error::NotDataUrl => f.write_str("not a data: URL"),
            Error::Url(e) => write!(f, "URL parser failure: {e:?}"),
            Error::NoComma => f.write_str("no ',' in data: URL"),
            Error::Base64 => f.write_str("body is not valid forgiving-base64"),
        }
    }
}

/// Parse `input` with the URL parser and run the data: URL processor on it.
pub fn parse(input: &str) -> Result<DataUrl, Error> {
    let url = match url::parse(input) {
        Ok(u) => u,
        Err(UrlError::NoScheme | UrlError::SpecialScheme) => return Err(Error::NotDataUrl),
        Err(e) => {
            // Only report a URL failure when the scheme is data.
            return Err(if scheme_is_data(input) { Error::Url(e) } else { Error::NotDataUrl });
        }
    };
    process(&url)
}

fn scheme_is_data(input: &str) -> bool {
    let t = input.trim_start_matches(|c: char| c <= '\u{20}');
    let mut it = t.chars().filter(|&c| !matches!(c, '\t' | '\n' | '\r'));
    let mut s = String::new();
    for c in it.by_ref() {
        if c == ':' {
            return s.eq_ignore_ascii_case("data");
        }
        s.push(c);
        if s.len() > 4 {
            return false;
        }
    }
    false
}

/// The data: URL processor on a parsed URL.
pub fn process(url: &Url) -> Result<DataUrl, Error> {
    if url.scheme != "data" {
        return Err(Error::NotDataUrl);
    }
    let serialized = url.serialize(true);
    process_serialized(&serialized["data:".len()..])
}

/// Steps 4 onward of the processor, on the serialized URL without `data:`.
pub(crate) fn process_serialized(input: &str) -> Result<DataUrl, Error> {
    let comma = input.find(',').ok_or(Error::NoComma)?;
    let mut mime: &str = input[..comma].trim_matches(|c: char| c.is_ascii() && base64::is_ascii_whitespace(c as u8));
    let mut body = percent::decode(&input.as_bytes()[comma + 1..]);
    let mut is_b64 = false;
    if let Some(rest) = strip_base64_marker(mime) {
        body = base64::forgiving_decode(&body).ok_or(Error::Base64)?;
        mime = rest;
        is_b64 = true;
    }
    let owned;
    if mime.starts_with(';') {
        owned = alloc::format!("text/plain{mime}");
        mime = &owned;
    }
    let mime_type = MimeType::parse(mime).unwrap_or_else(MimeType::text_plain_us_ascii);
    Ok(DataUrl { mime_type, body, base64: is_b64 })
}

/// If `mime` ends with `;`, zero or more spaces, and `base64` (any case),
/// return it without that suffix.
pub(crate) fn strip_base64_marker(mime: &str) -> Option<&str> {
    let b = mime.as_bytes();
    if b.len() < 6 || !b[b.len() - 6..].eq_ignore_ascii_case(b"base64") {
        return None;
    }
    let rest = mime[..b.len() - 6].trim_end_matches(' ');
    rest.strip_suffix(';')
}
