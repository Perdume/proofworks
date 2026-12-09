//! WHATWG Encoding Standard "get an encoding": charset label to the decoder a
//! browser uses. <https://encoding.spec.whatwg.org/#concept-encoding-get>
//!
//! The label table is generated from the standard's `encodings.json`
//! (`research/mimeguard/gen_encoding_table.py`); `tests/encoding.rs` checks it.

#[path = "encoding_table.rs"]
mod table;

pub use table::Encoding;

/// ASCII whitespace: TAB, LF, FF, CR, SPACE.
#[inline]
fn is_ascii_ws(c: u8) -> bool {
    matches!(c, b'\t' | b'\n' | b'\x0c' | b'\r' | b' ')
}

/// "Get an encoding" from a label: trim ASCII whitespace, match ASCII
/// case-insensitively against the 228 labels. `None` is failure.
pub fn from_label(label: &str) -> Option<Encoding> {
    from_label_bytes(label.as_bytes())
}

/// [`from_label`] on bytes (a label is ASCII, so any byte >= 0x80 fails).
pub fn from_label_bytes(label: &[u8]) -> Option<Encoding> {
    let mut a = 0;
    let mut b = label.len();
    while a < b && is_ascii_ws(label[a]) {
        a += 1;
    }
    while b > a && is_ascii_ws(label[b - 1]) {
        b -= 1;
    }
    let l = &label[a..b];
    if l.is_empty() || l.len() > table::MAX_LABEL_LEN {
        return None;
    }
    let mut buf = [0u8; table::MAX_LABEL_LEN];
    for (d, s) in buf.iter_mut().zip(l) {
        *d = s.to_ascii_lowercase();
    }
    let key = &buf[..l.len()];
    table::LABELS.binary_search_by(|(lab, _)| lab.as_bytes().cmp(key)).ok().map(|i| table::LABELS[i].1)
}

impl Encoding {
    /// Whether ASCII bytes decode to the same ASCII text, so markup such as
    /// `<script>` is seen by both an ASCII-minded filter and the browser.
    /// False for UTF-16BE/LE, ISO-2022-JP (escape sequences switch the
    /// meaning of ASCII bytes) and replacement (the whole body becomes U+FFFD).
    pub fn is_ascii_compatible(self) -> bool {
        !matches!(self, Encoding::Utf16be | Encoding::Utf16le | Encoding::Iso2022Jp | Encoding::Replacement)
    }

    /// Every label of this encoding.
    pub fn labels(self) -> impl Iterator<Item = &'static str> {
        table::LABELS.iter().filter(move |(_, e)| *e == self).map(|(l, _)| *l)
    }
}
