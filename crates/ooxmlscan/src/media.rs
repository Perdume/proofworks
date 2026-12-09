//! Metadata inside pictures (JPEG, PNG, TIFF): where and with what a photo was
//! taken and who made it, and a stripper that removes it while keeping the
//! orientation so the picture still shows the right way up.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

/// Metadata found in one picture.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ImageMeta {
    /// Latitude, longitude in degrees (south and west negative).
    pub gps: Option<(f64, f64)>,
    /// (Korean label, value) pairs worth showing.
    pub fields: Vec<(&'static str, String)>,
    /// Kinds of metadata blocks present (EXIF, XMP, PNG text ...).
    pub blocks: Vec<&'static str>,
}

impl ImageMeta {
    pub fn is_empty(&self) -> bool {
        self.gps.is_none() && self.fields.is_empty() && self.blocks.is_empty()
    }
}

#[derive(Clone, Copy)]
struct Tiff<'a> {
    b: &'a [u8],
    le: bool,
}

impl<'a> Tiff<'a> {
    fn new(b: &'a [u8]) -> Option<Tiff<'a>> {
        let le = match b.get(..4)? {
            [b'I', b'I', 42, 0] => true,
            [b'M', b'M', 0, 42] => false,
            _ => return None,
        };
        Some(Tiff { b, le })
    }
    fn u16(&self, at: usize) -> Option<u16> {
        let s = self.b.get(at..at.checked_add(2)?)?;
        Some(if self.le { u16::from_le_bytes([s[0], s[1]]) } else { u16::from_be_bytes([s[0], s[1]]) })
    }
    fn u32(&self, at: usize) -> Option<u32> {
        let s = self.b.get(at..at.checked_add(4)?)?;
        let a = [s[0], s[1], s[2], s[3]];
        Some(if self.le { u32::from_le_bytes(a) } else { u32::from_be_bytes(a) })
    }
    /// Entries of the IFD at `off`: (tag, type, count, value-or-offset position).
    fn ifd(&self, off: usize) -> Vec<(u16, u16, u32, usize)> {
        let mut out = Vec::new();
        let Some(n) = self.u16(off) else { return out };
        for i in 0..(n as usize).min(512) {
            let e = off + 2 + i * 12;
            let (Some(tag), Some(typ), Some(count)) = (self.u16(e), self.u16(e + 2), self.u32(e + 4)) else { break };
            let size = type_size(typ).saturating_mul(count as usize);
            let pos = if size <= 4 {
                e + 8
            } else {
                match self.u32(e + 8) {
                    Some(o) => o as usize,
                    None => break,
                }
            };
            out.push((tag, typ, count, pos));
        }
        out
    }
    fn bytes(&self, typ: u16, count: u32, pos: usize) -> Option<&'a [u8]> {
        let len = type_size(typ).checked_mul(count as usize)?;
        if len > 1 << 20 {
            return None;
        }
        self.b.get(pos..pos.checked_add(len)?)
    }
    fn ascii(&self, typ: u16, count: u32, pos: usize) -> Option<String> {
        let raw = self.bytes(typ, count, pos)?;
        let raw = raw.split(|&c| c == 0).next().unwrap_or(raw);
        let s = match core::str::from_utf8(raw) {
            Ok(s) => String::from(s),
            Err(_) => raw.iter().map(|&c| if c.is_ascii() { c as char } else { '\u{FFFD}' }).collect(),
        };
        let s = String::from(s.trim());
        if s.is_empty() { None } else { Some(s) }
    }
    fn utf16(&self, typ: u16, count: u32, pos: usize) -> Option<String> {
        let raw = self.bytes(typ, count, pos)?;
        let units = raw.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).take_while(|&u| u != 0);
        let s: String = char::decode_utf16(units).map(|c| c.unwrap_or('\u{FFFD}')).collect();
        let s = String::from(s.trim());
        if s.is_empty() { None } else { Some(s) }
    }
    fn rational(&self, pos: usize, i: usize) -> Option<f64> {
        let n = self.u32(pos + i * 8)? as f64;
        let d = self.u32(pos + i * 8 + 4)? as f64;
        if d == 0.0 { None } else { Some(n / d) }
    }
    fn short_or_long(&self, typ: u16, pos: usize) -> Option<u32> {
        match typ {
            3 => self.u16(pos).map(u32::from),
            4 => self.u32(pos),
            _ => None,
        }
    }
}

fn type_size(typ: u16) -> usize {
    match typ {
        1 | 2 | 6 | 7 => 1,
        3 | 8 => 2,
        4 | 9 | 11 => 4,
        5 | 10 | 12 => 8,
        _ => 1,
    }
}

const IFD0_TEXT: &[(u16, &str)] = &[
    (0x010E, "설명"),
    (0x010F, "카메라 제조사"),
    (0x0110, "카메라 모델"),
    (0x0131, "프로그램"),
    (0x0132, "수정 날짜"),
    (0x013B, "만든 사람"),
    (0x8298, "저작권"),
];
const IFD0_XP: &[(u16, &str)] =
    &[(0x9C9B, "제목"), (0x9C9C, "설명"), (0x9C9D, "만든 사람"), (0x9C9E, "키워드"), (0x9C9F, "주제")];
const EXIF_TEXT: &[(u16, &str)] = &[
    (0x9003, "촬영 날짜"),
    (0xA430, "카메라 소유자"),
    (0xA431, "카메라 일련번호"),
    (0xA435, "렌즈 일련번호"),
    (0xA420, "사진 고유 번호"),
];

fn parse_tiff(b: &[u8], meta: &mut ImageMeta) {
    let Some(t) = Tiff::new(b) else { return };
    let Some(ifd0) = t.u32(4) else { return };
    let mut exif_off = None;
    let mut gps_off = None;
    for (tag, typ, count, pos) in t.ifd(ifd0 as usize) {
        if let Some((_, label)) = IFD0_TEXT.iter().find(|(k, _)| *k == tag) {
            if let Some(v) = t.ascii(typ, count, pos) {
                meta.fields.push((label, v));
            }
        } else if let Some((_, label)) = IFD0_XP.iter().find(|(k, _)| *k == tag) {
            if let Some(v) = t.utf16(typ, count, pos) {
                meta.fields.push((label, v));
            }
        } else if tag == 0x8769 {
            exif_off = t.short_or_long(typ, pos);
        } else if tag == 0x8825 {
            gps_off = t.short_or_long(typ, pos);
        }
    }
    if let Some(off) = exif_off {
        for (tag, typ, count, pos) in t.ifd(off as usize) {
            if let Some((_, label)) = EXIF_TEXT.iter().find(|(k, _)| *k == tag) {
                if let Some(v) = t.ascii(typ, count, pos) {
                    meta.fields.push((label, v));
                }
            } else if tag == 0x9286 {
                // UserComment: 8-byte character code, then text.
                if let Some(raw) = t.bytes(typ, count, pos) {
                    if raw.len() > 8 {
                        let body = &raw[8..];
                        let s = if raw.starts_with(b"UNICODE\0") {
                            let units = body.chunks_exact(2).map(|c| {
                                if t.le { u16::from_le_bytes([c[0], c[1]]) } else { u16::from_be_bytes([c[0], c[1]]) }
                            });
                            char::decode_utf16(units.take_while(|&u| u != 0)).map(|c| c.unwrap_or('\u{FFFD}')).collect()
                        } else {
                            String::from_utf8_lossy(body.split(|&c| c == 0).next().unwrap_or(body)).into_owned()
                        };
                        let s = String::from(s.trim());
                        if !s.is_empty() {
                            meta.fields.push(("사용자 설명", s));
                        }
                    }
                }
            }
        }
    }
    if let Some(off) = gps_off {
        let mut lat = None;
        let mut lon = None;
        let mut lat_ref = b'N';
        let mut lon_ref = b'E';
        for (tag, typ, count, pos) in t.ifd(off as usize) {
            match tag {
                1 => lat_ref = t.bytes(typ, count, pos).and_then(|b| b.first().copied()).unwrap_or(b'N'),
                3 => lon_ref = t.bytes(typ, count, pos).and_then(|b| b.first().copied()).unwrap_or(b'E'),
                2 | 4 if typ == 5 && count >= 3 => {
                    let d =
                        (|| Some(t.rational(pos, 0)? + t.rational(pos, 1)? / 60.0 + t.rational(pos, 2)? / 3600.0))();
                    if tag == 2 {
                        lat = d;
                    } else {
                        lon = d;
                    }
                }
                _ => {}
            }
        }
        if let (Some(a), Some(o)) = (lat, lon) {
            let a = if lat_ref == b'S' { -a } else { a };
            let o = if lon_ref == b'W' { -o } else { o };
            if (-90.0..=90.0).contains(&a) && (-180.0..=180.0).contains(&o) && !(a == 0.0 && o == 0.0) {
                meta.gps = Some((a, o));
            }
        }
    }
}

fn xmp_value(x: &str, key: &str) -> Option<String> {
    // attribute form key="v" or element form <key>v</key> / <key><rdf:Seq><rdf:li>v
    if let Some(i) = x.find(&format!("{key}=\"")) {
        let s = &x[i + key.len() + 2..];
        let v = &s[..s.find('"')?];
        return Some(String::from(v));
    }
    let open = format!("<{key}>");
    let i = x.find(&open)? + open.len();
    let rest = &x[i..];
    let close = rest.find(&format!("</{key}>"))?;
    let mut inner = &rest[..close];
    // strip nested tags
    let mut out = String::new();
    while let Some(lt) = inner.find('<') {
        out.push_str(&inner[..lt]);
        match inner[lt..].find('>') {
            Some(gt) => inner = &inner[lt + gt + 1..],
            None => break,
        }
    }
    out.push_str(inner);
    let out = String::from(out.trim());
    if out.is_empty() { None } else { Some(out) }
}

fn parse_xmp(b: &[u8], meta: &mut ImageMeta) {
    meta.blocks.push("XMP");
    let x = String::from_utf8_lossy(b);
    for (key, label) in [
        ("dc:creator", "만든 사람"),
        ("photoshop:AuthorsPosition", "만든 사람 직위"),
        ("xmp:CreatorTool", "프로그램"),
        ("Iptc4xmpCore:Location", "장소"),
        ("photoshop:City", "도시"),
    ] {
        if let Some(v) = xmp_value(&x, key) {
            meta.fields.push((label, v));
        }
    }
    if meta.gps.is_none() {
        if let (Some(a), Some(o)) = (xmp_value(&x, "exif:GPSLatitude"), xmp_value(&x, "exif:GPSLongitude")) {
            if let (Some(a), Some(o)) = (xmp_coord(&a), xmp_coord(&o)) {
                meta.gps = Some((a, o));
            }
        }
    }
}

/// XMP GPS coordinate: `37,33.99N` or `37,33,59.4N`.
fn xmp_coord(s: &str) -> Option<f64> {
    let s = s.trim();
    let last = s.char_indices().last()?.0;
    let (body, hemi) = s.split_at(last);
    let sign = match hemi {
        "N" | "E" => 1.0,
        "S" | "W" => -1.0,
        _ => return None,
    };
    let mut parts = body.split(',').map(crate::style::parse_f64);
    let d = parts.next()??;
    let m = parts.next().flatten().unwrap_or(0.0);
    let sec = parts.next().flatten().unwrap_or(0.0);
    Some(sign * (d + m / 60.0 + sec / 3600.0))
}

/// Kind of picture by its signature.
pub fn image_kind(b: &[u8]) -> Option<&'static str> {
    if b.starts_with(&[0xFF, 0xD8, 0xFF]) {
        Some("jpeg")
    } else if b.starts_with(b"\x89PNG\r\n\x1a\n") {
        Some("png")
    } else if b.starts_with(b"II*\0") || b.starts_with(b"MM\0*") {
        Some("tiff")
    } else if b.starts_with(b"GIF8") {
        Some("gif")
    } else if b.starts_with(b"BM") {
        Some("bmp")
    } else if b.len() > 12 && &b[..4] == b"RIFF" && &b[8..12] == b"WEBP" {
        Some("webp")
    } else {
        None
    }
}

/// JPEG segments: (marker, start of segment incl. marker, end).
fn jpeg_segments(b: &[u8]) -> Vec<(u8, usize, usize)> {
    let mut out = Vec::new();
    let mut i = 2;
    while i + 4 <= b.len() && b[i] == 0xFF {
        let m = b[i + 1];
        if m == 0xFF {
            i += 1;
            continue;
        }
        if m == 0xD9 || m == 0xDA || (0xD0..=0xD7).contains(&m) || m == 0x01 {
            break;
        }
        let len = u16::from_be_bytes([b[i + 2], b[i + 3]]) as usize;
        if len < 2 || i + 2 + len > b.len() {
            break;
        }
        out.push((m, i, i + 2 + len));
        i += 2 + len;
    }
    out
}

/// PNG chunks: (type, start, end incl. CRC).
fn png_chunks(b: &[u8]) -> Vec<([u8; 4], usize, usize)> {
    let mut out = Vec::new();
    let mut i = 8;
    while i + 12 <= b.len() {
        let len = u32::from_be_bytes([b[i], b[i + 1], b[i + 2], b[i + 3]]) as usize;
        let typ = [b[i + 4], b[i + 5], b[i + 6], b[i + 7]];
        let Some(end) = (i + 12).checked_add(len) else { break };
        if end > b.len() {
            break;
        }
        out.push((typ, i, end));
        if &typ == b"IEND" {
            break;
        }
        i = end;
    }
    out
}

/// Metadata of a picture; `None` when the bytes are not a picture this reads.
pub fn read(b: &[u8]) -> Option<ImageMeta> {
    let mut meta = ImageMeta::default();
    match image_kind(b)? {
        "jpeg" => {
            for (m, s, e) in jpeg_segments(b) {
                let body = &b[s + 4..e];
                match m {
                    0xE1 if body.starts_with(b"Exif\0\0") => parse_tiff(&body[6..], &mut meta),
                    0xE1 if body.starts_with(b"http://ns.adobe.com/xap/1.0/\0") => parse_xmp(&body[29..], &mut meta),
                    0xED => meta.blocks.push("IPTC"),
                    0xFE => {
                        meta.blocks.push("COM");
                        let s = String::from_utf8_lossy(body);
                        let s = s.trim();
                        if !s.is_empty() {
                            meta.fields.push(("주석", String::from(s)));
                        }
                    }
                    _ => {}
                }
            }
        }
        "png" => {
            for (typ, s, e) in png_chunks(b) {
                let data = &b[s + 8..e - 4];
                match &typ {
                    b"eXIf" => parse_tiff(data, &mut meta),
                    b"tEXt" | b"iTXt" | b"zTXt" => {
                        meta.blocks.push("PNG text");
                        let key_end = data.iter().position(|&c| c == 0).unwrap_or(data.len());
                        let key = String::from_utf8_lossy(&data[..key_end]).into_owned();
                        let text = match &typ {
                            b"tEXt" => Some(
                                data.get(key_end + 1..).unwrap_or(&[]).iter().map(|&c| c as char).collect::<String>(),
                            ),
                            b"iTXt" => {
                                // key\0 flag method lang\0 translated\0 text
                                let rest = data.get(key_end + 1..).unwrap_or(&[]);
                                if rest.first() == Some(&0) && rest.len() > 2 {
                                    let rest = &rest[2..];
                                    let mut it = rest.splitn(3, |&c| c == 0);
                                    let _lang = it.next();
                                    let _tr = it.next();
                                    it.next().map(|t| String::from_utf8_lossy(t).into_owned())
                                } else {
                                    None
                                }
                            }
                            _ => None,
                        };
                        if key == "XML:com.adobe.xmp" {
                            if let Some(t) = &text {
                                parse_xmp(t.as_bytes(), &mut meta);
                            }
                        } else if let Some(t) = text {
                            let t = String::from(t.trim());
                            if !t.is_empty() {
                                meta.fields.push(("그림 글", format!("{key}: {t}")));
                            }
                        }
                    }
                    _ => {}
                }
            }
        }
        "tiff" => parse_tiff(b, &mut meta),
        _ => {}
    }
    Some(meta)
}

/// JPEG orientation (EXIF 0x0112), if present.
fn jpeg_orientation(b: &[u8]) -> Option<u16> {
    for (m, s, e) in jpeg_segments(b) {
        let body = &b[s + 4..e];
        if m == 0xE1 && body.starts_with(b"Exif\0\0") {
            let t = Tiff::new(&body[6..])?;
            let ifd0 = t.u32(4)? as usize;
            for (tag, typ, _, pos) in t.ifd(ifd0) {
                if tag == 0x0112 && typ == 3 {
                    return t.u16(pos);
                }
            }
        }
    }
    None
}

/// The picture without its metadata blocks (EXIF, XMP, IPTC, comments; PNG text
/// and eXIf chunks). A JPEG keeps a minimal EXIF block holding only its
/// orientation, so it is still shown the right way up. `None`: nothing to strip
/// or not a format this handles.
pub fn strip(b: &[u8]) -> Option<Vec<u8>> {
    match image_kind(b)? {
        "jpeg" => {
            let segs = jpeg_segments(b);
            let drop = |m: u8, s: usize, e: usize| {
                let body = &b[s + 4..e];
                (m == 0xE1 && (body.starts_with(b"Exif\0\0") || body.starts_with(b"http://ns.adobe.com/")))
                    || m == 0xED
                    || m == 0xFE
            };
            if !segs.iter().any(|&(m, s, e)| drop(m, s, e)) {
                return None;
            }
            let orient = jpeg_orientation(b);
            let mut out = Vec::with_capacity(b.len());
            out.extend_from_slice(&b[..2]);
            let mut wrote_exif = false;
            let mut at = 2;
            for &(m, s, e) in &segs {
                if drop(m, s, e) {
                    if !wrote_exif {
                        if let Some(o) = orient.filter(|&o| o != 1) {
                            // APP1: "Exif\0\0" + TIFF(II, IFD0 with one SHORT entry 0x0112).
                            let mut tiff = Vec::new();
                            tiff.extend_from_slice(b"II*\0");
                            tiff.extend_from_slice(&8u32.to_le_bytes());
                            tiff.extend_from_slice(&1u16.to_le_bytes());
                            tiff.extend_from_slice(&0x0112u16.to_le_bytes());
                            tiff.extend_from_slice(&3u16.to_le_bytes());
                            tiff.extend_from_slice(&1u32.to_le_bytes());
                            tiff.extend_from_slice(&o.to_le_bytes());
                            tiff.extend_from_slice(&[0, 0]);
                            tiff.extend_from_slice(&0u32.to_le_bytes());
                            let len = (2 + 6 + tiff.len()) as u16;
                            out.extend_from_slice(&[0xFF, 0xE1]);
                            out.extend_from_slice(&len.to_be_bytes());
                            out.extend_from_slice(b"Exif\0\0");
                            out.extend_from_slice(&tiff);
                        }
                        wrote_exif = true;
                    }
                } else {
                    out.extend_from_slice(&b[s..e]);
                }
                at = e;
            }
            out.extend_from_slice(&b[at..]);
            Some(out)
        }
        "png" => {
            let chunks = png_chunks(b);
            let drop = |t: &[u8; 4]| matches!(t, b"tEXt" | b"iTXt" | b"zTXt" | b"eXIf");
            if !chunks.iter().any(|(t, _, _)| drop(t)) {
                return None;
            }
            let mut out = Vec::with_capacity(b.len());
            out.extend_from_slice(&b[..8]);
            let mut at = 8;
            for (t, s, e) in &chunks {
                if !drop(t) {
                    out.extend_from_slice(&b[*s..*e]);
                }
                at = *e;
            }
            out.extend_from_slice(&b[at..]);
            Some(out)
        }
        _ => None,
    }
}

/// Printer name from a DEVMODEW blob (first 32 UTF-16LE units).
pub fn devmode_printer(b: &[u8]) -> Option<String> {
    let raw = b.get(..64)?;
    let units = raw.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).take_while(|&u| u != 0);
    let s: String = char::decode_utf16(units).map(|c| c.unwrap_or('\u{FFFD}')).collect();
    let s = String::from(s.trim());
    if s.is_empty() || s.chars().any(|c| c.is_control()) { None } else { Some(s) }
}

/// File system paths (`C:\...`, `\\server\...`) in a binary blob, ASCII or UTF-16LE.
pub fn paths_in(b: &[u8], max: usize) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let path_char = |c: u16| c >= 0x20 && c != 0x7F && !matches!(c, 0x22 | 0x2A | 0x3C | 0x3E | 0x3F | 0x7C);
    // ASCII / UTF-8
    let mut i = 0;
    while i + 3 < b.len() && out.len() < max {
        let drive = b[i].is_ascii_alphabetic() && b[i + 1] == b':' && b[i + 2] == b'\\';
        let unc = b[i] == b'\\' && b[i + 1] == b'\\' && b[i + 2].is_ascii_alphanumeric();
        if drive || unc {
            let mut j = i;
            while j < b.len() && (b[j] >= 0x80 || path_char(b[j] as u16)) {
                j += 1;
            }
            if j - i >= 6 {
                let s = String::from_utf8_lossy(&b[i..j]).into_owned();
                if !out.contains(&s) {
                    out.push(s);
                }
            }
            i = j.max(i + 1);
        } else {
            i += 1;
        }
    }
    // UTF-16LE
    let mut i = 0;
    while i + 8 < b.len() && out.len() < max {
        let u = |k: usize| u16::from_le_bytes([b[k], b[k + 1]]);
        let c0 = u(i);
        let drive =
            c0 < 0x80 && (c0 as u8).is_ascii_alphabetic() && u(i + 2) == b':' as u16 && u(i + 4) == b'\\' as u16;
        let unc = c0 == b'\\' as u16 && u(i + 2) == b'\\' as u16;
        if drive || unc {
            let mut units = Vec::new();
            let mut j = i;
            while j + 1 < b.len() && path_char(u(j)) {
                units.push(u(j));
                j += 2;
            }
            if units.len() >= 6 {
                let s: String = char::decode_utf16(units).map(|c| c.unwrap_or('\u{FFFD}')).collect();
                if !out.contains(&s) {
                    out.push(s);
                }
            }
            i = j.max(i + 2);
        } else {
            i += 1;
        }
    }
    out
}

/// `37.56650, 126.97800` for display.
pub fn format_gps(g: (f64, f64)) -> String {
    fn five(x: f64) -> String {
        let neg = x < 0.0;
        let a = if neg { -x } else { x };
        let scaled = (a * 100000.0 + 0.5) as u64;
        format!("{}{}.{:05}", if neg { "-" } else { "" }, scaled / 100000, scaled % 100000)
    }
    format!("{}, {}", five(g.0), five(g.1))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn xmp_coordinates() {
        assert!((xmp_coord("37,33.99N").unwrap() - 37.5665).abs() < 1e-4);
        assert!((xmp_coord("126,58.68E").unwrap() - 126.978).abs() < 1e-3);
        assert!(xmp_coord("12").is_none());
    }

    #[test]
    fn gps_format() {
        assert_eq!(format_gps((37.5665, 126.978)), "37.56650, 126.97800");
        assert_eq!(format_gps((-33.5, -70.25)), "-33.50000, -70.25000");
    }
}
