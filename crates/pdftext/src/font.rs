//! Fonts: from a [`FontInput`] to "next code, its text, its width".
//!
//! Simple fonts (Type1, MMType1, TrueType, Type3): one byte per code, text
//! from ToUnicode, then `/Differences` glyph names, then the base encoding
//! (named, or the font's built-in one), widths from `/Widths`, else the
//! standard 14 AFM widths, else `/MissingWidth`. Composite fonts (Type0):
//! codes by the encoding CMap (predefined by name or embedded), text from
//! ToUnicode, else straight from the code for the Unicode CMaps and CP949,
//! widths from `/W` by CID (the predefined Uni* CMaps are not CID-keyed: see
//! [`cid_width_for`]).

use crate::cmap::{CMap, Chars, Cp949, Predef, predef};
use crate::tables;
use crate::{Encoding, FontInput, FontKind, WItem};
use alloc::vec::Vec;

/// Glyph name to characters: `uniXXXX...`, `uXXXX[XX]`, the Adobe Glyph
/// List subset, suffixes after `.` dropped, `_` ligatures split.
pub(crate) fn glyph_name_into(n: &[u8], out: &mut Chars) {
    let base = match n.iter().position(|&c| c == b'.') {
        Some(0) => return,
        Some(p) => &n[..p],
        None => n,
    };
    if base.contains(&b'_') {
        for part in base.split(|&c| c == b'_') {
            one_name(part, out);
        }
        return;
    }
    one_name(base, out);
}

fn hex4(s: &[u8]) -> Option<u32> {
    let mut v = 0u32;
    for &c in s {
        v = v * 16
            + match c {
                b'0'..=b'9' => c - b'0',
                b'A'..=b'F' => c - b'A' + 10,
                b'a'..=b'f' => c - b'a' + 10,
                _ => return None,
            } as u32;
    }
    Some(v)
}

fn one_name(n: &[u8], out: &mut Chars) {
    if n.is_empty() {
        return;
    }
    if let Ok(i) = tables::AGL.binary_search_by(|e| e.0.as_bytes().cmp(n)) {
        if let Some(c) = char::from_u32(tables::AGL[i].1) {
            out.push(c);
        }
        return;
    }
    if n.len() >= 7 && n.starts_with(b"uni") && (n.len() - 3) % 4 == 0 {
        let mut tmp = Chars::default();
        let mut ok = true;
        let mut units: Vec<u16> = Vec::new();
        for ch in n[3..].chunks(4) {
            match hex4(ch) {
                Some(v) => units.push(v as u16),
                None => {
                    ok = false;
                    break;
                }
            }
        }
        if ok {
            crate::cmap::units_into(&units, &mut tmp);
            for &c in tmp.as_slice() {
                out.push(c);
            }
            return;
        }
    }
    if n.len() >= 5 && n.len() <= 7 && n[0] == b'u' {
        if let Some(v) = hex4(&n[1..]) {
            if let Some(c) = char::from_u32(v) {
                if !(0xD800..0xE000).contains(&v) {
                    out.push(c);
                }
            }
        }
    }
}

/// Which standard 14 metrics a font name stands for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Std {
    Helvetica,
    HelveticaBold,
    TimesRoman,
    TimesBold,
    TimesItalic,
    TimesBoldItalic,
    Courier,
    Symbol,
    Dingbats,
}

fn std14(base: &[u8]) -> Option<Std> {
    let b = match base.iter().position(|&c| c == b'+') {
        Some(6) => &base[7..],
        _ => base,
    };
    let low: Vec<u8> = b
        .iter()
        .filter(|c| **c != b' ' && **c != b'-' && **c != b',')
        .map(|c| c.to_ascii_lowercase())
        .collect();
    let has = |p: &[u8]| low.windows(p.len()).any(|w| w == p);
    let bold = has(b"bold") || has(b"black") || has(b"heavy");
    let italic = has(b"italic") || has(b"oblique");
    if low.starts_with(b"helvetica") || low.starts_with(b"arial") {
        return Some(if bold {
            Std::HelveticaBold
        } else {
            Std::Helvetica
        });
    }
    if low.starts_with(b"times") {
        return Some(match (bold, italic) {
            (false, false) => Std::TimesRoman,
            (true, false) => Std::TimesBold,
            (false, true) => Std::TimesItalic,
            (true, true) => Std::TimesBoldItalic,
        });
    }
    if low.starts_with(b"courier") {
        return Some(Std::Courier);
    }
    if low == b"symbol" {
        return Some(Std::Symbol);
    }
    if low.starts_with(b"zapfdingbats") || low == b"dingbats" {
        return Some(Std::Dingbats);
    }
    None
}

fn std_width(s: Std, code: u8, ch: Option<char>) -> Option<f64> {
    let by_uni = |t: &[(u16, u16)]| -> Option<f64> {
        let c = ch? as u32;
        if c > 0xFFFF {
            return None;
        }
        t.binary_search_by_key(&(c as u16), |e| e.0)
            .ok()
            .map(|i| t[i].1 as f64)
    };
    match s {
        Std::Helvetica => by_uni(tables::W_HELVETICA),
        Std::HelveticaBold => by_uni(tables::W_HELVETICA_BOLD),
        Std::TimesRoman => by_uni(tables::W_TIMES_ROMAN),
        Std::TimesBold => by_uni(tables::W_TIMES_BOLD),
        Std::TimesItalic => by_uni(tables::W_TIMES_ITALIC),
        Std::TimesBoldItalic => by_uni(tables::W_TIMES_BOLDITALIC),
        Std::Courier => Some(600.0),
        Std::Symbol => Some(tables::W_SYMBOL[code as usize] as f64).filter(|w| *w > 0.0),
        Std::Dingbats => Some(tables::W_ZAPFDINGBATS[code as usize] as f64).filter(|w| *w > 0.0),
    }
}

fn base_encoding(name: &[u8]) -> Option<&'static [u16; 256]> {
    Some(match name {
        b"WinAnsiEncoding" => &tables::ENC_WINANSI,
        b"MacRomanEncoding" => &tables::ENC_MACROMAN,
        b"StandardEncoding" => &tables::ENC_STANDARD,
        b"PDFDocEncoding" => &tables::ENC_PDFDOC,
        b"MacExpertEncoding" => &tables::ENC_MACEXPERT,
        _ => return None,
    })
}

#[derive(Clone, Debug)]
enum Codes {
    /// One byte per code.
    Simple,
    /// A predefined CMap.
    Predef(Predef),
    /// An embedded encoding CMap.
    Embedded(CMap),
}

/// A font ready to show strings.
pub(crate) struct Font {
    codes: Codes,
    /// Simple fonts: text of each code (start, count in `pool`).
    one: [(u32, u8); 256],
    /// Simple fonts: width of each code, glyph space units (1000 per em for non-Type3).
    w1: [f64; 256],
    /// Simple fonts: whether the code has any text.
    mapped1: [bool; 256],
    pool: Vec<char>,
    tounicode: Option<CMap>,
    /// CID widths: sorted (first, last, width).
    w: Vec<(u32, u32, f64)>,
    dw: f64,
    /// Predefined Uni* CMap of an Adobe CJK collection: ASCII codes are CIDs 1-95.
    ascii_cids: bool,
    /// Vertical writing (`-V` CMap or WMode 1).
    pub vertical: bool,
    /// Glyph space to text space: x scale (1/1000 for all but Type3).
    pub fm_x: f64,
    cp: Option<Cp949>,
}

/// The width a predefined Uni* CMap's code gets: the CMaps map Unicode to
/// CIDs, so `/W` (keyed by CID) cannot be read with the code. ASCII
/// (U+0020-U+007E) is CIDs 1-95 in every Adobe CJK collection (proportional
/// Latin), so those are read from `/W`; everything else gets half width (500)
/// below U+2E80 and full width (1000) from there on (P26/P27: reading `/W`
/// with the code puts the table cells together).
pub(crate) fn cid_width_for(f: &Font, code: u32, ch: Option<char>) -> f64 {
    if f.ascii_cids && (0x20..=0x7E).contains(&code) {
        if let Some(w) = f.cid_w(code - 0x1F) {
            return w;
        }
        return 500.0;
    }
    match ch {
        Some(c) if (c as u32) >= 0x2E80 => 1000.0,
        Some(_) => 500.0,
        None => f.dw,
    }
}

impl Font {
    fn cid_w(&self, cid: u32) -> Option<f64> {
        let i = self.w.partition_point(|e| e.0 <= cid);
        if i > 0 {
            let e = self.w[i - 1];
            if cid <= e.1 {
                return Some(e.2);
            }
        }
        None
    }

    pub(crate) fn new(fi: &FontInput) -> Font {
        let mut f = Font {
            codes: Codes::Simple,
            one: [(0, 0); 256],
            w1: [0.0; 256],
            mapped1: [false; 256],
            pool: Vec::new(),
            tounicode: fi.to_unicode.as_deref().map(CMap::parse),
            w: Vec::new(),
            dw: 1000.0,
            ascii_cids: false,
            vertical: false,
            fm_x: 0.001,
            cp: None,
        };
        if fi.subtype == FontKind::Type0 {
            f.dw = fi.dw.unwrap_or(1000.0);
            // W array: c [w1 w2 ...] | c_first c_last w
            let mut i = 0;
            let w = &fi.cid_widths;
            while i < w.len() {
                match (w.get(i), w.get(i + 1), w.get(i + 2)) {
                    (Some(WItem::Num(a)), Some(WItem::List(l)), _) => {
                        let a = *a as u32;
                        for (k, x) in l.iter().enumerate() {
                            f.w.push((a + k as u32, a + k as u32, *x));
                        }
                        i += 2;
                    }
                    (Some(WItem::Num(a)), Some(WItem::Num(b)), Some(WItem::Num(x))) => {
                        if *b >= *a {
                            f.w.push((*a as u32, *b as u32, *x));
                        }
                        i += 3;
                    }
                    _ => i += 1,
                }
                if f.w.len() > 1 << 20 {
                    break;
                }
            }
            f.w.sort_by_key(|e| e.0);
            match &fi.encoding {
                Encoding::EmbeddedCMap(data) => {
                    let m = CMap::parse(data);
                    f.vertical = m.vertical;
                    // usecmap of a predefined CMap with no codespace of its own
                    if !m.has_codespace() {
                        if let Some(u) = &m.usecmap {
                            let (p, v) = predef(u);
                            f.vertical |= v;
                            f.codes = Codes::Predef(p);
                        } else {
                            f.codes = Codes::Predef(Predef::Identity);
                        }
                    } else {
                        f.codes = Codes::Embedded(m);
                    }
                }
                Encoding::Named(n) | Encoding::CMapName(n) => {
                    let (p, v) = predef(n);
                    f.codes = Codes::Predef(p);
                    f.vertical = v;
                }
                _ => f.codes = Codes::Predef(Predef::Identity),
            }
            if let Codes::Predef(p) = f.codes {
                let ord = fi
                    .cid_system_info
                    .as_ref()
                    .map(|c| c.1.as_slice())
                    .unwrap_or(b"");
                f.ascii_cids = matches!(
                    p,
                    Predef::Ucs2 | Predef::Utf16 | Predef::Utf8 | Predef::Utf32
                ) && matches!(ord, b"Korea1" | b"Japan1" | b"GB1" | b"CNS1");
                if p == Predef::Cp949 {
                    f.cp = Some(Cp949::new());
                }
            }
            return f;
        }
        // simple font
        let std = if fi.widths.is_empty() {
            std14(&fi.base_font)
        } else {
            None
        };
        let builtin_std = std14(&fi.base_font);
        type Diffs = [(u32, Vec<u8>)];
        let (base_name, diffs): (Option<&[u8]>, &Diffs) = match &fi.encoding {
            Encoding::Named(n) | Encoding::CMapName(n) => (Some(n), &[]),
            Encoding::Differences { base, diffs } => (base.as_deref(), diffs),
            _ => (None, &[]),
        };
        let base: &[u16; 256] = match base_name.and_then(base_encoding) {
            Some(b) => b,
            None => match builtin_std {
                Some(Std::Symbol) => &tables::ENC_SYMBOL,
                Some(Std::Dingbats) => &tables::ENC_ZAPFDINGBATS,
                // TrueType without an encoding: WinAnsi (P26); Type1, MMType1 and Type3: their built-in, Standard
                _ if fi.subtype == FontKind::TrueType => &tables::ENC_WINANSI,
                _ => &tables::ENC_STANDARD,
            },
        };
        let mut diff_text: Vec<Option<(u32, u8)>> = alloc::vec![None; 256];
        for (code, name) in diffs {
            if *code < 256 {
                let mut c = Chars::default();
                glyph_name_into(name, &mut c);
                let ps = f.pool.len() as u32;
                f.pool.extend_from_slice(c.as_slice());
                diff_text[*code as usize] = Some((ps, c.n as u8));
            }
        }
        if fi.subtype == FontKind::Type3 {
            // glyph space to text space; the em size of a Type3 font is not known (its glyphs are
            // drawn by procedures), so the font size stays the size
            if let Some(m) = fi.font_matrix {
                if m[0].is_finite() && m[0] != 0.0 {
                    f.fm_x = m[0];
                }
            }
        }
        let missing = fi.missing_width.unwrap_or(0.0);
        let no_widths = fi.widths.is_empty() && std.is_none();
        for code in 0..256usize {
            let mut c = Chars::default();
            let mut mapped = false;
            if let Some(tu) = &f.tounicode {
                mapped = tu.lookup(1, code as u32, &mut c);
            }
            if !mapped {
                if let Some((s, n)) = diff_text[code] {
                    for &ch in &f.pool[s as usize..s as usize + n as usize] {
                        c.push(ch);
                    }
                    mapped = n > 0;
                } else if base[code] != 0 {
                    if let Some(ch) = char::from_u32(base[code] as u32) {
                        c.push(ch);
                        mapped = true;
                    }
                }
            }
            let ps = f.pool.len() as u32;
            f.pool.extend_from_slice(c.as_slice());
            f.one[code] = (ps, c.n as u8);
            f.mapped1[code] = mapped;
            let first = c.as_slice().first().copied();
            let fc = fi.first_char as usize;
            f.w1[code] = if code >= fc && code - fc < fi.widths.len() {
                fi.widths[code - fc]
            } else if let Some(s) = std {
                std_width(s, code as u8, first).unwrap_or(missing)
            } else if no_widths {
                // no metrics at all: an average width keeps letters apart (0 would stack them)
                500.0
            } else {
                missing
            };
        }
        f
    }

    /// The length of the next code in `s` (not empty).
    #[inline]
    pub(crate) fn code_len(&self, s: &[u8]) -> usize {
        match &self.codes {
            Codes::Simple => 1,
            Codes::Predef(p) => p.code_len(s),
            Codes::Embedded(m) => m.code_len(s),
        }
    }

    /// Text of a code into `out`; false when the font has no Unicode for it.
    #[inline]
    pub(crate) fn text(&self, c: &[u8], out: &mut Chars) -> bool {
        out.clear();
        match &self.codes {
            Codes::Simple => {
                let k = c[0] as usize;
                let (s, n) = self.one[k];
                for &ch in &self.pool[s as usize..s as usize + n as usize] {
                    out.push(ch);
                }
                self.mapped1[k]
            }
            Codes::Predef(p) => {
                let code = be(c);
                if let Some(tu) = &self.tounicode {
                    if tu.lookup(c.len(), code, out) {
                        return true;
                    }
                }
                match &self.cp {
                    Some(cp) => p.text(c, cp, out),
                    None => p.text(c, &DUMMY_CP, out),
                }
            }
            Codes::Embedded(_) => {
                let code = be(c);
                match &self.tounicode {
                    Some(tu) => tu.lookup(c.len(), code, out),
                    None => false,
                }
            }
        }
    }

    /// Width of a code in glyph space units (1000 per em, or the Type3
    /// glyph space); multiply by [`Font::fm_x`] for text space.
    #[inline]
    pub(crate) fn width(&self, c: &[u8], first: Option<char>) -> f64 {
        match &self.codes {
            Codes::Simple => self.w1[c[0] as usize],
            Codes::Predef(p) => {
                let code = be(c);
                match p {
                    Predef::Identity => self.cid_w(code).unwrap_or(self.dw),
                    Predef::Ucs2 | Predef::Utf16 | Predef::Utf8 | Predef::Utf32 => {
                        cid_width_for(self, code, first)
                    }
                    Predef::Cp949 => {
                        if c.len() == 1 {
                            self.cid_w(code.saturating_sub(0x1F))
                                .filter(|_| (0x20..=0x7E).contains(&code))
                                .unwrap_or(500.0)
                        } else {
                            1000.0
                        }
                    }
                    _ => {
                        if c.len() == 1 {
                            500.0
                        } else {
                            self.dw
                        }
                    }
                }
            }
            Codes::Embedded(m) => {
                let code = be(c);
                match m.cid(c.len(), code) {
                    Some(cid) => self.cid_w(cid).unwrap_or(self.dw),
                    None => self.dw,
                }
            }
        }
    }
}

static DUMMY_CP: Cp949 = Cp949::empty();

impl Cp949 {
    /// A rank table that decodes nothing in the hangul areas (fonts that are
    /// not CP949 never ask).
    pub(crate) const fn empty() -> Cp949 {
        Cp949::from_prefix([0u16; tables::KSX_HANGUL.len() + 1])
    }
}

#[inline]
fn be(b: &[u8]) -> u32 {
    let mut v: u32 = 0;
    for &x in b.iter().take(4) {
        v = v << 8 | x as u32;
    }
    v
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names() {
        let t = |n: &[u8]| {
            let mut c = Chars::default();
            glyph_name_into(n, &mut c);
            c.as_slice().iter().collect::<alloc::string::String>()
        };
        assert_eq!(t(b"A"), "A");
        assert_eq!(t(b"uniAC00"), "가");
        assert_eq!(t(b"uni00410042"), "AB");
        assert_eq!(t(b"u1D400"), "\u{1D400}");
        assert_eq!(t(b"Euro"), "€");
        assert_eq!(t(b"f_i"), "fi");
        assert_eq!(t(b"a.sc"), "a");
        assert_eq!(t(b"g123"), "");
        assert_eq!(t(b"space"), " ");
    }

    #[test]
    fn std_names() {
        assert_eq!(std14(b"ABCDEF+Arial,Bold"), Some(Std::HelveticaBold));
        assert_eq!(
            std14(b"TimesNewRomanPS-BoldItalicMT"),
            Some(Std::TimesBoldItalic)
        );
        assert_eq!(std14(b"Courier-Oblique"), Some(Std::Courier));
        assert_eq!(std14(b"Batang"), None);
    }
}
