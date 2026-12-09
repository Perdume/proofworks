//! Cell styles as far as visibility goes: number formats that display nothing,
//! font colours that match the fill, tiny fonts. Colours resolve through the
//! theme (with tint) and the indexed palette, as Excel does.

use crate::xml::{self, Element};
use alloc::collections::BTreeMap;
use alloc::string::String;
use alloc::vec::Vec;

pub type Rgb = [u8; 3];

/// Excel's default indexed palette (0..=63), 64 = system foreground, 65 = system background.
const INDEXED: [u32; 66] = [
    0x000000, 0xFFFFFF, 0xFF0000, 0x00FF00, 0x0000FF, 0xFFFF00, 0xFF00FF, 0x00FFFF, 0x000000, 0xFFFFFF, 0xFF0000,
    0x00FF00, 0x0000FF, 0xFFFF00, 0xFF00FF, 0x00FFFF, 0x800000, 0x008000, 0x000080, 0x808000, 0x800080, 0x008080,
    0xC0C0C0, 0x808080, 0x9999FF, 0x993366, 0xFFFFCC, 0xCCFFFF, 0x660066, 0xFF8080, 0x0066CC, 0xCCCCFF, 0x000080,
    0xFF00FF, 0xFFFF00, 0x00FFFF, 0x800080, 0x800000, 0x008080, 0x0000FF, 0x00CCFF, 0xCCFFFF, 0xCCFFCC, 0xFFFF99,
    0x99CCFF, 0xFF99CC, 0xCC99FF, 0xFFCC99, 0x3366FF, 0x33CCCC, 0x99CC00, 0xFFCC00, 0xFF9900, 0xFF6600, 0x666699,
    0x969696, 0x003366, 0x339966, 0x003300, 0x333300, 0x993300, 0x993366, 0x333399, 0x333333, 0x000000, 0xFFFFFF,
];

/// Office 2013+ default theme in Excel's index order: lt1, dk1, lt2, dk2, accent1..6, hlink, folHlink.
const DEFAULT_THEME: [u32; 12] = [
    0xFFFFFF, 0x000000, 0xE7E6E6, 0x44546A, 0x4472C4, 0xED7D31, 0xA5A5A5, 0xFFC000, 0x5B9BD5, 0x70AD47, 0x0563C1,
    0x954F72,
];

fn rgb(v: u32) -> Rgb {
    [(v >> 16) as u8, (v >> 8) as u8, v as u8]
}

/// Theme colours in Excel's index order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Theme {
    pub colors: [Rgb; 12],
}

impl Default for Theme {
    fn default() -> Self {
        let mut colors = [[0; 3]; 12];
        for (i, c) in DEFAULT_THEME.iter().enumerate() {
            colors[i] = rgb(*c);
        }
        Theme { colors }
    }
}

fn parse_hex(s: &str) -> Option<u32> {
    let s = s.trim();
    if s.is_empty() || s.len() > 8 {
        return None;
    }
    u32::from_str_radix(s, 16).ok()
}

impl Theme {
    /// Read `a:clrScheme` from a theme part; missing entries keep the default.
    pub fn parse(root: &Element) -> Theme {
        let mut t = Theme::default();
        let Some(scheme) = root.descendants().find(|e| e.local == "clrScheme") else { return t };
        let order = [
            "lt1", "dk1", "lt2", "dk2", "accent1", "accent2", "accent3", "accent4", "accent5", "accent6", "hlink",
            "folHlink",
        ];
        for (i, name) in order.iter().enumerate() {
            let Some(e) = scheme.child(name) else { continue };
            let Some(c) = e.elements().next() else { continue };
            let v = match c.local.as_str() {
                "srgbClr" => c.attr("val").and_then(parse_hex),
                "sysClr" => c.attr("lastClr").and_then(parse_hex).or(match c.attr("val") {
                    Some("windowText") => Some(0x000000),
                    Some("window") => Some(0xFFFFFF),
                    _ => None,
                }),
                _ => None,
            };
            if let Some(v) = v {
                t.colors[i] = rgb(v);
            }
        }
        t
    }
}

/// Apply an Excel tint (-1..=1) to a colour through HLS lightness.
pub fn apply_tint(c: Rgb, tint: f64) -> Rgb {
    if tint == 0.0 || !(tint > -1.01 && tint < 1.01) {
        return c;
    }
    let (h, l, s) = rgb_to_hls(c);
    let l = if tint < 0.0 { l * (1.0 + tint) } else { l * (1.0 - tint) + tint };
    hls_to_rgb(h, clamp01(l), s)
}

fn clamp01(x: f64) -> f64 {
    x.clamp(0.0, 1.0)
}

fn rgb_to_hls(c: Rgb) -> (f64, f64, f64) {
    let r = c[0] as f64 / 255.0;
    let g = c[1] as f64 / 255.0;
    let b = c[2] as f64 / 255.0;
    let max = if r > g {
        if r > b { r } else { b }
    } else if g > b {
        g
    } else {
        b
    };
    let min = if r < g {
        if r < b { r } else { b }
    } else if g < b {
        g
    } else {
        b
    };
    let l = (max + min) / 2.0;
    if max == min {
        return (0.0, l, 0.0);
    }
    let d = max - min;
    let s = if l > 0.5 { d / (2.0 - max - min) } else { d / (max + min) };
    let h = if max == r {
        (g - b) / d + if g < b { 6.0 } else { 0.0 }
    } else if max == g {
        (b - r) / d + 2.0
    } else {
        (r - g) / d + 4.0
    };
    (h / 6.0, l, s)
}

fn hue(p: f64, q: f64, mut t: f64) -> f64 {
    if t < 0.0 {
        t += 1.0;
    }
    if t > 1.0 {
        t -= 1.0;
    }
    if t < 1.0 / 6.0 {
        p + (q - p) * 6.0 * t
    } else if t < 0.5 {
        q
    } else if t < 2.0 / 3.0 {
        p + (q - p) * (2.0 / 3.0 - t) * 6.0
    } else {
        p
    }
}

fn to_byte(x: f64) -> u8 {
    let v = clamp01(x) * 255.0 + 0.5;
    v as u8
}

fn hls_to_rgb(h: f64, l: f64, s: f64) -> Rgb {
    if s == 0.0 {
        let v = to_byte(l);
        return [v, v, v];
    }
    let q = if l < 0.5 { l * (1.0 + s) } else { l + s - l * s };
    let p = 2.0 * l - q;
    [to_byte(hue(p, q, h + 1.0 / 3.0)), to_byte(hue(p, q, h)), to_byte(hue(p, q, h - 1.0 / 3.0))]
}

/// sRGB channel to linear light, scaled by 10_000 (WCAG 2 formula, precomputed).
fn linear(c: u8) -> f64 {
    // Piecewise sRGB transfer; the power part uses a cubic fit accurate to 0.2%
    // over [0.04045, 1], which is plenty for a "can anyone read this" threshold.
    let x = c as f64 / 255.0;
    if x <= 0.04045 {
        x / 12.92
    } else {
        // ((x + 0.055) / 1.055)^2.4 approximated by exp-free rational fit.
        let y = (x + 0.055) / 1.055;
        // y^2.4 = y^2 * y^0.4; y^0.4 via two Newton steps on z^5 = y^2.
        let y2 = y * y;
        let mut z = 0.6 * y + 0.4; // initial guess for y^0.4 on [0.05, 1]
        for _ in 0..6 {
            let z4 = z * z * z * z;
            z -= (z4 * z - y2) / (5.0 * z4);
        }
        y2 * z
    }
}

/// WCAG relative luminance.
pub fn luminance(c: Rgb) -> f64 {
    0.2126 * linear(c[0]) + 0.7152 * linear(c[1]) + 0.0722 * linear(c[2])
}

/// WCAG contrast ratio (1 = identical, 21 = black on white).
pub fn contrast(a: Rgb, b: Rgb) -> f64 {
    let (la, lb) = (luminance(a), luminance(b));
    let (hi, lo) = if la > lb { (la, lb) } else { (lb, la) };
    (hi + 0.05) / (lo + 0.05)
}

/// Below this contrast ratio text counts as invisible against its background.
pub const FADED_CONTRAST: f64 = 1.25;
/// At or below this point size text counts as unreadable.
pub const TINY_POINTS: f64 = 2.0;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Font {
    /// None: automatic (black).
    pub color: Option<Rgb>,
    pub size: Option<f64>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fill {
    /// No fill: the window background (white).
    None,
    Solid(Rgb),
    /// Patterns and gradients: no single background colour.
    Mixed,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Xf {
    pub numfmt: u32,
    pub font: u32,
    pub fill: u32,
}

/// What the scanner needs from `styles.xml`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Styles {
    pub xfs: Vec<Xf>,
    pub numfmts: BTreeMap<u32, String>,
    pub fonts: Vec<Font>,
    pub fills: Vec<Fill>,
}

/// Value classes a number format treats differently.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ValueClass {
    Text,
    Number(f64),
}

impl Styles {
    pub fn parse(root: &Element, theme: &Theme) -> Styles {
        let mut palette: Vec<Rgb> = INDEXED.iter().map(|&v| rgb(v)).collect();
        if let Some(ic) = root.child("colors").and_then(|c| c.child("indexedColors")) {
            for (i, c) in ic.children_named("rgbColor").enumerate() {
                if let (Some(v), true) = (c.attr("rgb").and_then(parse_hex), i < 64) {
                    palette[i] = rgb(v & 0xFF_FFFF);
                }
            }
        }
        let color = |e: &Element| -> Option<Rgb> {
            if e.attr("auto").is_some_and(|v| v == "1" || v == "true") {
                return None;
            }
            let base = if let Some(v) = e.attr("rgb").and_then(parse_hex) {
                Some(rgb(v & 0xFF_FFFF))
            } else if let Some(i) = e.attr("theme").and_then(|v| v.parse::<usize>().ok()) {
                theme.colors.get(i).copied()
            } else if let Some(i) = e.attr("indexed").and_then(|v| v.parse::<usize>().ok()) {
                palette.get(i).copied()
            } else {
                None
            }?;
            let tint = e.attr("tint").and_then(parse_f64).unwrap_or(0.0);
            Some(apply_tint(base, tint))
        };
        let mut s = Styles::default();
        if let Some(nf) = root.child("numFmts") {
            for f in nf.children_named("numFmt") {
                if let (Some(id), Some(code)) = (f.attr("numFmtId").and_then(|v| v.parse().ok()), f.attr("formatCode"))
                {
                    s.numfmts.insert(id, code.into());
                }
            }
        }
        if let Some(fonts) = root.child("fonts") {
            for f in fonts.children_named("font") {
                let c = f.child("color").and_then(color);
                let size = f.child("sz").and_then(|e| e.attr("val")).and_then(parse_f64);
                s.fonts.push(Font { color: c, size });
            }
        }
        if let Some(fills) = root.child("fills") {
            for f in fills.children_named("fill") {
                let fill = if let Some(p) = f.child("patternFill") {
                    match p.attr("patternType").unwrap_or("none") {
                        "none" => Fill::None,
                        "solid" => match p.child("fgColor").and_then(color) {
                            Some(c) => Fill::Solid(c),
                            None => Fill::Mixed,
                        },
                        _ => Fill::Mixed,
                    }
                } else if f.child("gradientFill").is_some() {
                    Fill::Mixed
                } else {
                    Fill::None
                };
                s.fills.push(fill);
            }
        }
        if let Some(xfs) = root.child("cellXfs") {
            for x in xfs.children_named("xf") {
                let n = |k: &str| x.attr(k).and_then(|v| v.parse().ok()).unwrap_or(0);
                s.xfs.push(Xf { numfmt: n("numFmtId"), font: n("fontId"), fill: n("fillId") });
            }
        }
        s
    }

    pub fn from_part(text: &str, theme: &Theme) -> Result<Styles, xml::Error> {
        Ok(Styles::parse(&xml::parse(text)?, theme))
    }

    fn xf(&self, style: u32) -> Option<Xf> {
        self.xfs.get(style as usize).copied()
    }

    /// The custom number format code of a cell style, if it has one.
    pub fn format_code(&self, style: u32) -> Option<&str> {
        let xf = self.xf(style)?;
        self.numfmts.get(&xf.numfmt).map(String::as_str)
    }

    /// The number format of this style displays nothing for this value.
    pub fn hides_value(&self, style: u32, v: ValueClass) -> bool {
        self.format_code(style).is_some_and(|code| format_hides(code, v))
    }

    /// Contrast of the font colour against the fill, when both are known.
    pub fn contrast(&self, style: u32) -> Option<f64> {
        let xf = self.xf(style)?;
        let font = self.fonts.get(xf.font as usize)?;
        let fg = font.color.unwrap_or([0, 0, 0]);
        let bg = match self.fills.get(xf.fill as usize).copied().unwrap_or(Fill::None) {
            Fill::None => [255, 255, 255],
            Fill::Solid(c) => c,
            Fill::Mixed => return None,
        };
        Some(contrast(fg, bg))
    }

    pub fn font_size(&self, style: u32) -> Option<f64> {
        let xf = self.xf(style)?;
        self.fonts.get(xf.font as usize)?.size
    }
}

/// Decimal number parse without std (accepts what Excel writes: `-1.5E-3`).
pub fn parse_f64(s: &str) -> Option<f64> {
    let s = s.trim();
    let b = s.as_bytes();
    if b.is_empty() {
        return None;
    }
    let mut i = 0;
    let neg = match b[0] {
        b'-' => {
            i = 1;
            true
        }
        b'+' => {
            i = 1;
            false
        }
        _ => false,
    };
    let mut mant: f64 = 0.0;
    let mut digits = 0;
    let mut scale: i32 = 0;
    while i < b.len() && b[i].is_ascii_digit() {
        mant = mant * 10.0 + (b[i] - b'0') as f64;
        i += 1;
        digits += 1;
    }
    if i < b.len() && b[i] == b'.' {
        i += 1;
        while i < b.len() && b[i].is_ascii_digit() {
            mant = mant * 10.0 + (b[i] - b'0') as f64;
            scale -= 1;
            i += 1;
            digits += 1;
        }
    }
    if digits == 0 {
        return None;
    }
    if i < b.len() && (b[i] == b'e' || b[i] == b'E') {
        i += 1;
        let eneg = match b.get(i) {
            Some(b'-') => {
                i += 1;
                true
            }
            Some(b'+') => {
                i += 1;
                false
            }
            _ => false,
        };
        let mut e: i32 = 0;
        let start = i;
        while i < b.len() && b[i].is_ascii_digit() {
            e = e.saturating_mul(10).saturating_add((b[i] - b'0') as i32);
            i += 1;
        }
        if i == start {
            return None;
        }
        scale = scale.saturating_add(if eneg { -e } else { e });
    }
    if i != b.len() {
        return None;
    }
    let mut v = mant;
    let mut k = scale;
    while k > 0 {
        v *= 10.0;
        k -= 1;
        if v > 1e308 {
            break;
        }
    }
    while k < 0 {
        v /= 10.0;
        k += 1;
        if v == 0.0 {
            break;
        }
    }
    Some(if neg { -v } else { v })
}

/// Split a format code into sections at unquoted, unescaped `;`.
pub fn sections(code: &str) -> Vec<&str> {
    let b = code.as_bytes();
    let mut out = Vec::new();
    let mut start = 0;
    let mut i = 0;
    let mut quoted = false;
    let mut bracket = false;
    while i < b.len() {
        let c = b[i];
        if quoted {
            if c == b'"' {
                quoted = false;
            }
        } else if bracket {
            if c == b']' {
                bracket = false;
            }
        } else {
            match c {
                b'"' => quoted = true,
                b'[' => bracket = true,
                b'\\' | b'_' | b'*' => {
                    // Escaped / spacing / fill character: skip the next character.
                    i += 1;
                    while i < b.len() && (b[i] & 0xC0) == 0x80 {
                        i += 1;
                    }
                    if i < b.len() && b[i] >= 0x80 {
                        i += 1;
                        while i < b.len() && (b[i] & 0xC0) == 0x80 {
                            i += 1;
                        }
                        continue;
                    }
                }
                b';' => {
                    out.push(&code[start..i]);
                    start = i + 1;
                }
                _ => {}
            }
        }
        i += 1;
    }
    out.push(&code[start.min(code.len())..]);
    out
}

/// What a format section shows of the value.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct SectionInfo {
    shows_number: bool,
    shows_text: bool,
    condition: bool,
}

fn section_info(sec: &str) -> SectionInfo {
    let b = sec.as_bytes();
    let mut info = SectionInfo { shows_number: false, shows_text: false, condition: false };
    let mut i = 0;
    while i < b.len() {
        let c = b[i];
        match c {
            b'"' => {
                i += 1;
                while i < b.len() && b[i] != b'"' {
                    i += 1;
                }
            }
            b'\\' | b'_' | b'*' => {
                i += 1;
                // skip one (possibly multi-byte) character
                if i < b.len() && b[i] >= 0x80 {
                    i += 1;
                    while i < b.len() && (b[i] & 0xC0) == 0x80 {
                        i += 1;
                    }
                    continue;
                }
            }
            b'[' => {
                let close = b[i..].iter().position(|&x| x == b']').map(|p| i + p).unwrap_or(b.len());
                let inner = &sec[i + 1..close.min(sec.len())];
                let lower = inner.to_ascii_lowercase();
                if inner.starts_with(['<', '>', '=']) {
                    info.condition = true;
                } else if !lower.is_empty() && lower.bytes().all(|x| matches!(x, b'h' | b'm' | b's')) {
                    info.shows_number = true;
                }
                i = close;
            }
            b'0' | b'#' | b'?' => info.shows_number = true,
            b'@' => info.shows_text = true,
            b'g' | b'G' => {
                if sec.get(i..i + 7).is_some_and(|x| x.eq_ignore_ascii_case("general")) {
                    info.shows_number = true;
                    info.shows_text = true;
                    i += 6;
                } else {
                    info.shows_number = true; // era / date token
                }
            }
            b'y' | b'Y' | b'm' | b'M' | b'd' | b'D' | b'h' | b'H' | b's' | b'S' | b'e' | b'E' | b'b' | b'B' | b'a'
            | b'A' => info.shows_number = true,
            _ => {}
        }
        i += 1;
    }
    info
}

/// A format code displays nothing of this value (`;;;`, `;;;"x"`, `"비공개";"비공개"` ...).
pub fn format_hides(code: &str, v: ValueClass) -> bool {
    let secs = sections(code);
    if secs.len() > 4 {
        return false;
    }
    let infos: Vec<SectionInfo> = secs.iter().map(|s| section_info(s)).collect();
    if infos.iter().any(|i| i.condition) {
        return false;
    }
    match v {
        ValueClass::Text => {
            if secs.len() == 4 {
                !infos[3].shows_text
            } else if secs.len() == 1 {
                // A single section applies to text only when it has '@' or is General.
                false
            } else {
                false
            }
        }
        ValueClass::Number(x) => {
            let i = if x > 0.0 || secs.len() == 1 {
                0
            } else if x < 0.0 {
                1
            } else if secs.len() >= 3 {
                2
            } else {
                0
            };
            let info = infos[i.min(infos.len() - 1)];
            !info.shows_number
        }
    }
}
