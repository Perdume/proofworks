//! The `DocInfo` stream: fonts, character and paragraph shapes, numbering and
//! bullet definitions, styles and the picture (BinData) list.

use alloc::string::String;
use alloc::vec::Vec;

use crate::rec::{self, i32at, u16at, u32at, wstr};

#[derive(Clone, Debug, Default)]
pub struct DocInfo {
    pub section_count: u16,
    pub start_footnote: u16,
    pub start_endnote: u16,
    /// BinData list, in order; a picture's BinItem id is a 1-based index into it.
    pub bin: Vec<BinItem>,
    pub hangul_fonts: Vec<String>,
    pub char_shapes: Vec<CharShape>,
    pub para_shapes: Vec<ParaShape>,
    pub numberings: Vec<Numbering>,
    pub bullets: Vec<char>,
    pub styles: Vec<Style>,
}

#[derive(Clone, Debug, Default)]
pub struct BinItem {
    /// 0 link, 1 embedding, 2 storage.
    pub kind: u8,
    pub id: u16,
    pub ext: String,
    pub path: String,
}

impl BinItem {
    /// Stream name under `BinData/` ("BIN0001.jpg"), or the link path.
    pub fn name(&self) -> String {
        if self.kind == 0 {
            return self.path.clone();
        }
        let mut s = alloc::format!("BIN{:04X}", self.id);
        if !self.ext.is_empty() {
            s.push('.');
            s.push_str(&self.ext);
        }
        s
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct CharShape {
    pub font: u16,
    pub size: i32,
    pub prop: u32,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct ParaShape {
    pub prop1: u32,
    pub numbering_id: u16,
}

impl ParaShape {
    pub fn align(&self) -> u32 {
        (self.prop1 >> 2) & 7
    }
    /// 0 none, 1 outline (개요), 2 numbering, 3 bullet.
    pub fn head(&self) -> u32 {
        (self.prop1 >> 23) & 3
    }
    /// 0..=6.
    pub fn level(&self) -> usize {
        ((self.prop1 >> 25) & 7) as usize
    }
}

#[derive(Clone, Debug, Default)]
pub struct NumLevel {
    /// Number shape (0 = 1 2 3, 8 = 가 나 다, …).
    pub shape: u8,
    /// Format with `^n` placeholders ("^1.", "(^5)").
    pub format: String,
    pub start: u32,
}

#[derive(Clone, Debug, Default)]
pub struct Numbering {
    pub levels: Vec<NumLevel>,
}

#[derive(Clone, Debug, Default)]
pub struct Style {
    pub name: String,
}

/// Parse a decompressed DocInfo stream. Bad records are skipped; the bool says
/// whether anything was damaged.
pub fn parse(b: &[u8]) -> (DocInfo, bool) {
    let (recs, mut damaged) = rec::parse(b);
    let mut di = DocInfo { section_count: 1, start_footnote: 1, start_endnote: 1, ..Default::default() };
    let mut n_hangul_fonts: Option<usize> = None;
    let mut faces = 0usize;
    for r in &recs {
        let d = &b[r.start..r.end];
        match r.tag {
            rec::DOCUMENT_PROPERTIES => {
                di.section_count = u16at(d, 0);
                di.start_footnote = u16at(d, 4).max(1);
                di.start_endnote = u16at(d, 6).max(1);
            }
            rec::ID_MAPPINGS => {
                n_hangul_fonts = Some(u32at(d, 4) as usize);
            }
            rec::BIN_DATA => {
                let prop = u16at(d, 0);
                let kind = (prop & 0xF) as u8;
                let mut item = BinItem { kind, ..Default::default() };
                if kind == 0 {
                    let (abs, o) = wstr(d, 2);
                    let (rel, _) = wstr(d, o);
                    item.path = if rel.is_empty() { abs } else { rel };
                } else {
                    item.id = u16at(d, 2);
                    if kind == 1 {
                        item.ext = wstr(d, 4).0;
                    }
                }
                di.bin.push(item);
            }
            rec::FACE_NAME => {
                if n_hangul_fonts.is_none_or(|n| faces < n) {
                    di.hangul_fonts.push(wstr(d, 1).0);
                }
                faces += 1;
            }
            rec::CHAR_SHAPE => {
                di.char_shapes.push(CharShape { font: u16at(d, 0), size: i32at(d, 42), prop: u32at(d, 46) });
            }
            rec::PARA_SHAPE => {
                di.para_shapes.push(ParaShape { prop1: u32at(d, 0), numbering_id: u16at(d, 30) });
            }
            rec::NUMBERING => di.numberings.push(numbering(d)),
            rec::BULLET => {
                let c = u16at(d, 12) as u32;
                di.bullets.push(char::from_u32(c).filter(|c| !c.is_control()).unwrap_or('•'));
            }
            rec::STYLE => {
                let (name, _) = wstr(d, 0);
                di.styles.push(Style { name });
            }
            _ => {}
        }
    }
    if di.section_count == 0 {
        di.section_count = 1;
        damaged = true;
    }
    (di, damaged)
}

fn numbering(d: &[u8]) -> Numbering {
    let mut levels = Vec::new();
    let mut o = 0usize;
    for _ in 0..7 {
        let prop = u32at(d, o);
        let (mut format, next) = wstr(d, o + 12);
        o = next;
        if format.chars().count() > 64 {
            format = format.chars().take(64).collect();
        }
        levels.push(NumLevel { shape: ((prop >> 5) & 0xF) as u8, format, start: 1 });
    }
    // UINT16 start number, then (5.0.2.5 and later) one UINT32 start per level.
    o += 2;
    if d.len() >= o + 28 {
        let starts: Vec<u32> = (0..7).map(|k| u32at(d, o + 4 * k)).collect();
        if starts.iter().any(|&s| s != 0) {
            for (l, s) in levels.iter_mut().zip(starts) {
                l.start = s;
            }
        }
    }
    Numbering { levels }
}
