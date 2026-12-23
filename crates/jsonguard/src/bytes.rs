//! The step before JSON: how a reader turns the bytes of a document into the
//! text its parser reads. Measured with eight ways of reading JSON in Go,
//! Python and Node (research/round17/json/bytes, recorded in
//! `tests/data/bytes-record.tsv`).

use alloc::vec::Vec;

/// The UTF-8 byte order mark.
pub(crate) const BOM: &[u8] = b"\xef\xbb\xbf";

/// How many byte order marks at the front of `doc` some reader drops: one for
/// Python's `json.loads` of the bytes (it decodes them as `utf-8-sig`), a
/// `TextDecoder` and Node's `require()`, two for `Response.json()` (undici
/// drops one itself and decodes the rest with a `TextDecoder`, which drops
/// the next). A third is left for the parser, which refuses it.
pub(crate) fn leading_boms(doc: &[u8]) -> usize {
    let mut boms = 0;
    while boms < 2 && doc[boms * BOM.len()..].starts_with(BOM) {
        boms += 1;
    }
    boms
}

/// Whether Python's `json.loads` can decode `doc` as UTF-8. It decodes with
/// `surrogatepass`, so the three bytes UTF-8 would give a surrogate pass too.
pub(crate) fn python_decodes(mut doc: &[u8]) -> bool {
    while let Err(error) = core::str::from_utf8(doc) {
        doc = match &doc[error.valid_up_to()..] {
            [0xED, 0xA0..=0xBF, 0x80..=0xBF, rest @ ..] => rest,
            _ => return false,
        };
    }
    true
}

/// Bytes that Python's `json.loads` decodes as UTF-16 or UTF-32, not as UTF-8:
/// how it decodes them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Wide {
    /// Bytes to a code unit: 2 for UTF-16, 4 for UTF-32.
    unit: usize,
    big_endian: bool,
    /// The length of the byte order mark the codec drops (0 for none).
    bom: usize,
}

/// Whether Python's `json.loads` decodes `doc` as UTF-16 or UTF-32, as
/// `json.detect_encoding` decides it: by a UTF-32 or UTF-16 byte order mark,
/// else by which of the first four bytes are zero (JSON text starts with an
/// ASCII character, which is a zero byte and a nonzero one in UTF-16 and three
/// zero bytes and a nonzero one in UTF-32), or of the only two. Every other
/// reader takes the bytes for UTF-8.
pub(crate) fn wide(doc: &[u8]) -> Option<Wide> {
    let wide = |unit, big_endian, bom| Some(Wide { unit, big_endian, bom });
    match doc {
        [0, 0, 0xFE, 0xFF, ..] => wide(4, true, 4),
        [0xFF, 0xFE, 0, 0, ..] => wide(4, false, 4),
        [0xFE, 0xFF, ..] => wide(2, true, 2),
        [0xFF, 0xFE, ..] => wide(2, false, 2),
        [0, b1, _, _, ..] => wide(if *b1 == 0 { 4 } else { 2 }, true, 0),
        [_, 0, b2, b3, ..] => wide(if *b2 == 0 && *b3 == 0 { 4 } else { 2 }, false, 0),
        [0, _] => wide(2, true, 0),
        [_, 0] => wide(2, false, 0),
        _ => None,
    }
}

/// The text Python decodes `doc` to, written as UTF-8 for the scanner, or
/// `None` where decoding fails and `json.loads` raises: bytes that are not a
/// whole number of code units, or in UTF-32 a value past U+10FFFF. Python
/// decodes with `surrogatepass`, so a surrogate that is not half of a pair is
/// a code point of the text (written as the three bytes UTF-8 would give it).
pub(crate) fn decode(doc: &[u8], wide: Wide) -> Option<Vec<u8>> {
    let body = &doc[wide.bom..];
    if body.len() % wide.unit != 0 {
        return None;
    }
    let mut units = body.chunks_exact(wide.unit).map(|unit| {
        let byte = |k: usize| u32::from(unit[if wide.big_endian { k } else { unit.len() - 1 - k }]);
        (0..unit.len()).fold(0, |value, k| value << 8 | byte(k))
    });
    let mut text = Vec::with_capacity(body.len());
    while let Some(unit) = units.next() {
        let code_point = match unit {
            0x11_0000.. => return None, // only UTF-32 has room for one
            0xD800..=0xDBFF if wide.unit == 2 => {
                // A high surrogate and the low one after it are one character.
                let mut rest = units.clone();
                match rest.next() {
                    Some(low @ 0xDC00..=0xDFFF) => {
                        units = rest;
                        0x1_0000 + ((unit - 0xD800) << 10) + (low - 0xDC00)
                    }
                    _ => unit,
                }
            }
            _ => unit,
        };
        push_utf8(&mut text, code_point);
    }
    Some(text)
}

/// Append `code_point` (a surrogate too) to `text` as UTF-8 writes it.
fn push_utf8(text: &mut Vec<u8>, code_point: u32) {
    let continuation = |shift: u32| 0x80 | (code_point >> shift & 0x3F) as u8;
    match code_point {
        0..=0x7F => text.push(code_point as u8),
        0x80..=0x7FF => text.extend([0xC0 | (code_point >> 6) as u8, continuation(0)]),
        0x800..=0xFFFF => text.extend([0xE0 | (code_point >> 12) as u8, continuation(6), continuation(0)]),
        _ => text.extend([0xF0 | (code_point >> 18) as u8, continuation(12), continuation(6), continuation(0)]),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(doc: &[u8]) -> Option<Vec<u8>> {
        decode(doc, wide(doc)?)
    }

    #[test]
    fn python_decides_as_detect_encoding_does() {
        let (u16le, u16be) = (Some(Wide { unit: 2, big_endian: false, bom: 0 }), Some(Wide { unit: 2, big_endian: true, bom: 0 }));
        let (u32le, u32be) = (Some(Wide { unit: 4, big_endian: false, bom: 0 }), Some(Wide { unit: 4, big_endian: true, bom: 0 }));
        assert_eq!(wide(b"\x00\x00\xfe\xff"), Some(Wide { unit: 4, big_endian: true, bom: 4 }));
        assert_eq!(wide(b"\xff\xfe\x00\x00"), Some(Wide { unit: 4, big_endian: false, bom: 4 }));
        assert_eq!(wide(b"\xfe\xff"), Some(Wide { unit: 2, big_endian: true, bom: 2 }));
        assert_eq!(wide(b"\xff\xfe\x31\x00"), Some(Wide { unit: 2, big_endian: false, bom: 2 }));
        assert_eq!(wide(b"\x00\x31\x00\x32"), u16be);
        assert_eq!(wide(b"\x00\x00\x00\x31"), u32be);
        assert_eq!(wide(b"\x31\x00\x32\x00"), u16le);
        assert_eq!(wide(b"\x31\x00\x00\x32"), u16le);
        assert_eq!(wide(b"\x31\x00\x00\x00"), u32le);
        assert_eq!(wide(b"\x00\x31"), u16be);
        assert_eq!(wide(b"\x31\x00"), u16le);
        // UTF-8, with or without its byte order mark, and the lengths
        // detect_encoding does not look at.
        for doc in [&b"{}"[..], b"\xef\xbb\xbf{}", b"", b"\x00", b"\x31\x00\x32", b"\x00\x31\x32", b"1234"] {
            assert_eq!(wide(doc), None, "{doc:?}");
        }
    }

    #[test]
    fn decodes_as_python_with_surrogatepass() {
        assert_eq!(text(b"\xff\xfe{\x00}\x00").as_deref(), Some(&b"{}"[..]));
        assert_eq!(text(b"\x00{\x00}").as_deref(), Some(&b"{}"[..]));
        assert_eq!(text(b"\x00\x00\xfe\xff\x00\x00\x00\x31").as_deref(), Some(&b"1"[..]));
        // U+00E9 and U+1F600, the second as a surrogate pair.
        assert_eq!(text(b"\xe9\x00\x3d\xd8\x00\xde").as_deref(), Some("\u{e9}\u{1f600}".as_bytes()));
        // A surrogate that is not half of a pair is kept as one: a high one
        // before a character, at the end, a low one alone, one in UTF-32.
        assert_eq!(text(b"\x31\x00\x00\xd8\x32\x00").as_deref(), Some(&b"1\xed\xa0\x802"[..]));
        assert_eq!(text(b"\x31\x00\x00\xd8").as_deref(), Some(&b"1\xed\xa0\x80"[..]));
        assert_eq!(text(b"\x31\x00\x00\xdc").as_deref(), Some(&b"1\xed\xb0\x80"[..]));
        assert_eq!(text(b"\x31\x00\x00\x00\x00\xd8\x00\x00").as_deref(), Some(&b"1\xed\xa0\x80"[..]));
        // UTF-32 has no pairs: two surrogates are two code points.
        assert_eq!(text(b"\x31\x00\x00\x00\x3d\xd8\x00\x00\x00\xde\x00\x00").as_deref(), Some(&b"1\xed\xa0\xbd\xed\xb8\x80"[..]));
        // The first two bytes decide the byte order: a zero first is big-endian.
        assert_eq!(text(b"\x00\xd8\x31\x00").as_deref(), Some("\u{d8}\u{3100}".as_bytes()));
        // A byte order mark after the first is the character U+FEFF.
        assert_eq!(text(b"\xff\xfe\xff\xfe\x31\x00").as_deref(), Some(&b"\xef\xbb\xbf1"[..]));
        // Not a whole number of code units, and past U+10FFFF.
        assert_eq!(text(b"\x31\x00\x32\x00\x33"), None);
        assert_eq!(text(b"\xff\xfe\x00\x00\x31\x00\x00"), None);
        assert_eq!(text(b"\x31\x00\x00\x00\x00\x00\x11\x00"), None);
        assert_eq!(text(b"\x31\x00\x00\x00\xff\xff\x10\x00").as_deref(), Some(&b"1\xf4\x8f\xbf\xbf"[..]));
    }
}
