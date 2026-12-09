//! When a photo was taken and with which camera.
//!
//! JPEG, PNG, WebP and HEIC/AVIF: jpegmeta's `inspect` reports the EXIF
//! capture time (DateTimeOriginal, else DateTimeDigitized, else IFD0
//! DateTime, each with its OffsetTime and SubSecTime partner), make and model
//! (requested from it as R2-11, merged in PR 265); [`camera`] converts them and
//! falls back to an XMP date when EXIF has none. TIFF-based raw files (DNG,
//! NEF, ARW, CR2), which jpegmeta does not read, go through [`read_tiff`].

use crate::when::{DateTime, parse_iso, parse_offset, parse_subsec};

/// Which EXIF tag the time came from, best first.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum TakenTag {
    /// 0x9003, with OffsetTimeOriginal 0x9011 and SubSecTimeOriginal 0x9291.
    DateTimeOriginal,
    /// 0x9004, with OffsetTimeDigitized 0x9012 and SubSecTimeDigitized 0x9292.
    DateTimeDigitized,
    /// IFD0 0x0132 (the time the file was last changed by the camera or an editor),
    /// with OffsetTime 0x9010 and SubSecTime 0x9290.
    DateTime,
    /// XMP `exif:DateTimeOriginal`, `photoshop:DateCreated` or `xmp:CreateDate`.
    Xmp,
}

impl TakenTag {
    /// Name used in JSON.
    pub fn name(self) -> &'static str {
        match self {
            TakenTag::DateTimeOriginal => "DateTimeOriginal",
            TakenTag::DateTimeDigitized => "DateTimeDigitized",
            TakenTag::DateTime => "DateTime",
            TakenTag::Xmp => "XMP",
        }
    }
}

/// A capture time as the camera wrote it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Taken {
    /// Local wall time.
    pub at: DateTime,
    /// Milliseconds, when the camera wrote them.
    pub subsec_ms: Option<u16>,
    /// The camera's offset from UTC in minutes, when it wrote one.
    pub offset_min: Option<i16>,
    /// Where it came from.
    pub tag: TakenTag,
}

/// What a photo says about itself.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Camera {
    /// Capture time.
    pub taken: Option<Taken>,
    /// Make (IFD0 0x010F), trimmed.
    pub make: Option<String>,
    /// Model (IFD0 0x0110), trimmed.
    pub model: Option<String>,
}

/// A TIFF structure (EXIF block or TIFF-based file) with its byte order.
struct Tiff<'a> {
    d: &'a [u8],
    le: bool,
}

#[derive(Clone, Copy)]
struct Entry {
    tag: u16,
    typ: u16,
    count: u32,
    /// Offset of the value field inside the entry (where small values live).
    at: usize,
}

const MAX_ENTRIES: usize = 1024;

impl<'a> Tiff<'a> {
    fn new(d: &'a [u8]) -> Option<Tiff<'a>> {
        let le = match d.get(..4)? {
            [b'I', b'I', 42, 0] => true,
            [b'M', b'M', 0, 42] => false,
            _ => return None,
        };
        Some(Tiff { d, le })
    }
    fn u16(&self, o: usize) -> Option<u16> {
        let b = self.d.get(o..o.checked_add(2)?)?;
        Some(if self.le {
            u16::from_le_bytes([b[0], b[1]])
        } else {
            u16::from_be_bytes([b[0], b[1]])
        })
    }
    fn u32(&self, o: usize) -> Option<u32> {
        let b = self.d.get(o..o.checked_add(4)?)?;
        let a = [b[0], b[1], b[2], b[3]];
        Some(if self.le {
            u32::from_le_bytes(a)
        } else {
            u32::from_be_bytes(a)
        })
    }
    fn ifd(&self, off: usize) -> Vec<Entry> {
        let Some(n) = self.u16(off) else {
            return Vec::new();
        };
        let mut v = Vec::new();
        for i in 0..(n as usize).min(MAX_ENTRIES) {
            let e = off + 2 + 12 * i;
            let (Some(tag), Some(typ), Some(count)) =
                (self.u16(e), self.u16(e + 2), self.u32(e + 4))
            else {
                break;
            };
            v.push(Entry {
                tag,
                typ,
                count,
                at: e + 8,
            });
        }
        v
    }
    /// The bytes of an ASCII or UNDEFINED value (inline when 4 bytes or fewer).
    fn bytes(&self, e: &Entry) -> Option<&'a [u8]> {
        if !matches!(e.typ, 1 | 2 | 7) {
            return None;
        }
        let n = e.count as usize;
        if n > 4096 {
            return None;
        }
        let start = if n <= 4 {
            e.at
        } else {
            self.u32(e.at)? as usize
        };
        self.d.get(start..start.checked_add(n)?)
    }
    /// A LONG or IFD pointer value.
    fn pointer(&self, e: &Entry) -> Option<usize> {
        match (e.typ, e.count) {
            (4 | 13, 1) => self.u32(e.at).map(|v| v as usize),
            _ => None,
        }
    }
}

fn text(b: &[u8]) -> Option<String> {
    let end = b.iter().position(|&c| c == 0).unwrap_or(b.len());
    let s = String::from_utf8_lossy(&b[..end]);
    let s = s.trim();
    if s.is_empty() {
        return None;
    }
    Some(s.chars().take(64).collect())
}

/// Read a TIFF structure that starts at `d[0]` (`II*\0` or `MM\0*`).
pub fn read_tiff(d: &[u8]) -> Option<Camera> {
    let t = Tiff::new(d)?;
    let ifd0_off = t.u32(4)? as usize;
    let ifd0 = t.ifd(ifd0_off);
    let mut exif = Vec::new();
    if let Some(p) = ifd0
        .iter()
        .find(|e| e.tag == 0x8769)
        .and_then(|e| t.pointer(e))
    {
        if p != ifd0_off {
            exif = t.ifd(p);
        }
    }
    // Exif sub-IFD first, IFD0 as a fallback (some phones put the Exif tags in IFD0).
    let find = |tag: u16| -> Option<&[u8]> {
        exif.iter()
            .chain(ifd0.iter())
            .filter(|e| e.tag == tag)
            .find_map(|e| t.bytes(e))
    };
    let mut cam = Camera {
        make: ifd0
            .iter()
            .find(|e| e.tag == 0x010F)
            .and_then(|e| t.bytes(e))
            .and_then(text),
        model: ifd0
            .iter()
            .find(|e| e.tag == 0x0110)
            .and_then(|e| t.bytes(e))
            .and_then(text),
        taken: None,
    };
    for (tag, dt, off, sub) in [
        (TakenTag::DateTimeOriginal, 0x9003, 0x9011, 0x9291),
        (TakenTag::DateTimeDigitized, 0x9004, 0x9012, 0x9292),
        (TakenTag::DateTime, 0x0132, 0x9010, 0x9290),
    ] {
        if let Some(at) = find(dt).and_then(DateTime::parse_exif) {
            cam.taken = Some(Taken {
                at,
                subsec_ms: find(sub).and_then(parse_subsec),
                offset_min: find(off).and_then(parse_offset),
                tag,
            });
            break;
        }
    }
    Some(cam)
}

/// The payload of a segment that jpegmeta classified as XMP.
fn payload<'a>(format: jpegmeta::Format, seg: &jpegmeta::Seg, d: &'a [u8]) -> Option<&'a [u8]> {
    let s = d.get(seg.offset..seg.offset.checked_add(seg.len)?)?;
    match format {
        jpegmeta::Format::Jpeg => {
            // fill bytes, FF, marker, two length bytes
            let i = s.iter().position(|&b| b != 0xFF)?;
            s.get(i + 3..)
        }
        // length, type, data, CRC
        jpegmeta::Format::Png => s.get(8..s.len().checked_sub(4)?),
        // FourCC, little-endian size, data (and a pad byte)
        jpegmeta::Format::WebP => {
            let n = u32::from_le_bytes(s.get(4..8)?.try_into().ok()?) as usize;
            s.get(8..8usize.checked_add(n)?)
        }
        _ => None,
    }
}

/// Capture time, make and model of a photo that jpegmeta has inspected (`d`
/// is the file, or its start when that holds the metadata).
pub fn camera(info: &jpegmeta::Info, d: &[u8]) -> Camera {
    let mut cam = Camera {
        taken: info.taken.and_then(from_jpegmeta),
        make: info.make.as_deref().and_then(|s| text(s.as_bytes())),
        model: info.model.as_deref().and_then(|s| text(s.as_bytes())),
    };
    if cam.taken.is_none() {
        for seg in info
            .segments
            .iter()
            .filter(|s| s.kind == jpegmeta::Kind::Xmp)
        {
            if let Some(t) = payload(info.format, seg, d).and_then(xmp_taken) {
                cam.taken = Some(t);
                break;
            }
        }
    }
    cam
}

fn from_jpegmeta(t: jpegmeta::Taken) -> Option<Taken> {
    Some(Taken {
        at: DateTime::new(t.year, t.month, t.day, t.hour, t.minute, t.second)?,
        subsec_ms: t.subsec_ms,
        offset_min: t.offset_min,
        tag: match t.tag {
            jpegmeta::TakenTag::DateTimeOriginal => TakenTag::DateTimeOriginal,
            jpegmeta::TakenTag::DateTimeDigitized => TakenTag::DateTimeDigitized,
            jpegmeta::TakenTag::DateTime => TakenTag::DateTime,
        },
    })
}

/// Capture time from XMP text: `exif:DateTimeOriginal`, then
/// `photoshop:DateCreated`, then `xmp:CreateDate`, as an attribute
/// (`name="..."`) or an element (`<name>...</name>`).
pub fn xmp_taken(x: &[u8]) -> Option<Taken> {
    for key in [
        &b"exif:DateTimeOriginal"[..],
        b"photoshop:DateCreated",
        b"xmp:CreateDate",
    ] {
        let mut from = 0;
        while let Some(i) = find(&x[from..], key).map(|i| i + from) {
            from = i + key.len();
            let rest = &x[from..];
            let value = if rest.first() == Some(&b'=') && matches!(rest.get(1), Some(b'"' | b'\''))
            {
                let q = rest[1];
                let v = &rest[2..];
                &v[..v.iter().position(|&c| c == q).unwrap_or(0)]
            } else if rest.first() == Some(&b'>') && i > 0 && x[i - 1] == b'<' {
                let v = &rest[1..];
                &v[..v.iter().position(|&c| c == b'<').unwrap_or(0)]
            } else {
                continue;
            };
            if let Some((at, ms, off)) = parse_iso(value) {
                return Some(Taken {
                    at,
                    subsec_ms: ms,
                    offset_min: off,
                    tag: TakenTag::Xmp,
                });
            }
        }
    }
    None
}

fn find(h: &[u8], n: &[u8]) -> Option<usize> {
    if n.is_empty() || h.len() < n.len() {
        return None;
    }
    h.windows(n.len()).position(|w| w == n)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// The TIFF structure inside an EXIF payload: after an `Exif\0\0` (or
    /// `Exif\0\xFF`) prefix, or straight away.
    fn tiff_start(p: &[u8]) -> Option<&[u8]> {
        if p.len() >= 6 && &p[..4] == b"Exif" && p[4] == 0 {
            return Some(&p[6..]);
        }
        if p.len() >= 4 && (&p[..4] == b"II*\0" || &p[..4] == b"MM\0*") {
            return Some(p);
        }
        None
    }

    /// A big- or little-endian EXIF block: IFD0 (Make, Model, DateTime,
    /// ExifIFD pointer) and an Exif IFD with the given tags, as `Exif\0\0` + TIFF.
    pub fn exif_block(le: bool, ifd0: &[(u16, &[u8])], exif: &[(u16, &[u8])]) -> Vec<u8> {
        let p16 = |v: &mut Vec<u8>, x: u16| {
            v.extend_from_slice(&if le { x.to_le_bytes() } else { x.to_be_bytes() })
        };
        let p32 = |v: &mut Vec<u8>, x: u32| {
            v.extend_from_slice(&if le { x.to_le_bytes() } else { x.to_be_bytes() })
        };
        let mut t = Vec::new();
        t.extend_from_slice(if le { b"II*\0" } else { b"MM\0*" });
        p32(&mut t, 8);
        let n0 = ifd0.len() + 1;
        let ifd0_len = 2 + 12 * n0 + 4;
        let exif_off = 8 + ifd0_len;
        let exif_len = 2 + 12 * exif.len() + 4;
        let mut data_off = exif_off + exif_len;
        let mut data = Vec::new();
        let entry =
            |v: &mut Vec<u8>, tag: u16, val: &[u8], data: &mut Vec<u8>, data_off: &mut usize| {
                p16(v, tag);
                p16(v, 2);
                p32(v, val.len() as u32);
                if val.len() <= 4 {
                    let mut b = val.to_vec();
                    b.resize(4, 0);
                    v.extend_from_slice(&b);
                } else {
                    p32(v, *data_off as u32);
                    data.extend_from_slice(val);
                    *data_off += val.len();
                }
            };
        p16(&mut t, n0 as u16);
        for (tag, val) in ifd0 {
            entry(&mut t, *tag, val, &mut data, &mut data_off);
        }
        p16(&mut t, 0x8769);
        p16(&mut t, 4);
        p32(&mut t, 1);
        p32(&mut t, exif_off as u32);
        p32(&mut t, 0);
        p16(&mut t, exif.len() as u16);
        for (tag, val) in exif {
            entry(&mut t, *tag, val, &mut data, &mut data_off);
        }
        p32(&mut t, 0);
        t.extend_from_slice(&data);
        let mut out = b"Exif\0\0".to_vec();
        out.extend_from_slice(&t);
        out
    }

    #[test]
    fn original_time_with_offset_and_subseconds() {
        for le in [true, false] {
            let b = exif_block(
                le,
                &[
                    (0x010F, b"Apple\0"),
                    (0x0110, b"iPhone 15 Pro\0"),
                    (0x0132, b"2026:03:05 10:00:00\0"),
                ],
                &[
                    (0x9003, b"2026:03:02 14:30:15\0"),
                    (0x9004, b"2026:03:02 14:30:15\0"),
                    (0x9011, b"+09:00\0"),
                    (0x9291, b"12\0"),
                ],
            );
            let c = read_tiff(tiff_start(&b).unwrap()).unwrap();
            assert_eq!(c.make.as_deref(), Some("Apple"));
            assert_eq!(c.model.as_deref(), Some("iPhone 15 Pro"));
            let t = c.taken.unwrap();
            assert_eq!(t.at.display(), "2026-03-02 14:30:15");
            assert_eq!(
                (t.subsec_ms, t.offset_min, t.tag),
                (Some(120), Some(540), TakenTag::DateTimeOriginal)
            );
        }
    }

    #[test]
    fn falls_back_past_blank_and_zero_times() {
        let b = exif_block(
            true,
            &[(0x0132, b"2026:04:01 09:00:00\0")],
            &[
                (0x9003, b"0000:00:00 00:00:00\0"),
                (0x9004, b"                   \0"),
            ],
        );
        let t = read_tiff(tiff_start(&b).unwrap()).unwrap().taken.unwrap();
        assert_eq!(
            (t.at.display().as_str(), t.tag),
            ("2026-04-01 09:00:00", TakenTag::DateTime)
        );
        let b = exif_block(true, &[(0x010F, b"  \0")], &[(0x9003, b"bad")]);
        assert_eq!(
            read_tiff(tiff_start(&b).unwrap()).unwrap(),
            Camera::default()
        );
    }

    #[test]
    fn hostile_structures_do_not_panic() {
        let b = exif_block(
            false,
            &[(0x010F, b"Canon\0")],
            &[(0x9003, b"2026:03:02 14:30:15\0")],
        );
        let t = tiff_start(&b).unwrap().to_vec();
        for cut in 0..t.len() {
            let _ = read_tiff(&t[..cut]);
        }
        let mut x = t.clone();
        for i in 0..x.len() {
            for v in [0u8, 0xFF, 0x7F] {
                let old = x[i];
                x[i] = v;
                let _ = read_tiff(&x);
                x[i] = old;
            }
        }
        // an Exif pointer back to IFD0 does not loop
        let mut y = t.clone();
        let n0 = 2; // Make + pointer
        let ptr_value = 8 + 2 + 12 * (n0 - 1) + 8;
        y[ptr_value..ptr_value + 4].copy_from_slice(&8u32.to_be_bytes());
        assert_eq!(read_tiff(&y).unwrap().taken, None);
    }

    #[test]
    fn xmp_attribute_and_element() {
        let a = br#"<rdf:Description xmp:CreateDate="2026-03-07T15:04:05+09:00" photoshop:DateCreated="2026-03-07T15:04:05.500"/>"#;
        let t = xmp_taken(a).unwrap();
        assert_eq!(
            (t.at.display().as_str(), t.subsec_ms, t.offset_min),
            ("2026-03-07 15:04:05", Some(500), None)
        );
        let e = b"<exif:DateTimeOriginal>2026-01-01T00:00:01Z</exif:DateTimeOriginal>";
        assert_eq!(xmp_taken(e).unwrap().offset_min, Some(0));
        assert_eq!(xmp_taken(b"<x xmp:CreateDate=\"2026\"/>"), None);
    }
}
