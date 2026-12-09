//! HWP 5.0 data records: a 32-bit header (tag 10 bits, level 10 bits, size 12 bits;
//! size 0xFFF means a 32-bit size follows), then the data.

use alloc::vec::Vec;

pub const DOCUMENT_PROPERTIES: u16 = 16;
pub const ID_MAPPINGS: u16 = 17;
pub const BIN_DATA: u16 = 18;
pub const FACE_NAME: u16 = 19;
pub const CHAR_SHAPE: u16 = 21;
pub const NUMBERING: u16 = 23;
pub const BULLET: u16 = 24;
pub const PARA_SHAPE: u16 = 25;
pub const STYLE: u16 = 26;

pub const PARA_HEADER: u16 = 66;
pub const PARA_TEXT: u16 = 67;
pub const PARA_CHAR_SHAPE: u16 = 68;
pub const CTRL_HEADER: u16 = 71;
pub const LIST_HEADER: u16 = 72;
pub const TABLE: u16 = 77;
pub const SHAPE_COMPONENT_OLE: u16 = 84;
pub const SHAPE_COMPONENT_PICTURE: u16 = 85;
pub const SHAPE_COMPONENT_TEXTART: u16 = 90;
pub const CHART_DATA: u16 = 95;

#[derive(Clone, Copy, Debug)]
pub struct Rec {
    pub tag: u16,
    pub level: u16,
    pub start: usize,
    pub end: usize,
}

/// Split a stream into records. Returns the records and whether the stream ended
/// inside a record (which is then dropped).
pub fn parse(b: &[u8]) -> (Vec<Rec>, bool) {
    let mut out = Vec::new();
    let mut o = 0usize;
    while o < b.len() {
        if o + 4 > b.len() {
            return (out, true);
        }
        let h = u32::from_le_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]]);
        o += 4;
        let tag = (h & 0x3FF) as u16;
        let level = ((h >> 10) & 0x3FF) as u16;
        let mut size = (h >> 20) as usize;
        if size == 0xFFF {
            if o + 4 > b.len() {
                return (out, true);
            }
            size = u32::from_le_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]]) as usize;
            o += 4;
        }
        if size > b.len() - o {
            return (out, true);
        }
        out.push(Rec { tag, level, start: o, end: o + size });
        o += size;
    }
    (out, false)
}

/// Little-endian readers that return 0 past the end, so short records read as
/// zero-filled instead of failing.
pub fn u16at(b: &[u8], o: usize) -> u16 {
    match b.get(o..o + 2) {
        Some(s) => u16::from_le_bytes([s[0], s[1]]),
        None => 0,
    }
}
pub fn u32at(b: &[u8], o: usize) -> u32 {
    match b.get(o..o + 4) {
        Some(s) => u32::from_le_bytes([s[0], s[1], s[2], s[3]]),
        None => 0,
    }
}
pub fn i32at(b: &[u8], o: usize) -> i32 {
    u32at(b, o) as i32
}

/// A length-prefixed UTF-16 string (WORD count, then WCHARs) at `o`; returns the
/// string and the offset after it. Stops at the end of the record.
pub fn wstr(b: &[u8], o: usize) -> (alloc::string::String, usize) {
    let n = u16at(b, o) as usize;
    let start = o + 2;
    let avail = b.len().saturating_sub(start) / 2;
    let n2 = n.min(avail);
    let units = (0..n2).map(|k| u16at(b, start + 2 * k));
    let s = char::decode_utf16(units).map(|r| r.unwrap_or('\u{FFFD}')).collect();
    (s, start + 2 * n)
}

/// The four-character control id stored little-endian ('tbl ' is stored " lbt").
pub const fn id(s: &[u8; 4]) -> u32 {
    ((s[0] as u32) << 24) | ((s[1] as u32) << 16) | ((s[2] as u32) << 8) | (s[3] as u32)
}
