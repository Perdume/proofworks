//! TIFF structure inside EXIF: read the facts, and edit in place without moving anything.
//!
//! Every offset is checked; directories are visited at most once and at most
//! [`MAX_IFDS`] of them, so cycles and hostile counts cost nothing.
use crate::{Taken, TakenTag};
use alloc::string::String;
use alloc::vec::Vec;

const MAX_IFDS: usize = 16;

pub(crate) const TAG_ORIENTATION: u16 = 0x0112;
const TAG_XRES: u16 = 0x011A;
const TAG_YRES: u16 = 0x011B;
const TAG_RES_UNIT: u16 = 0x0128;
const TAG_EXIF_IFD: u16 = 0x8769;
const TAG_GPS_IFD: u16 = 0x8825;
const TAG_INTEROP_IFD: u16 = 0xA005;
const TAG_THUMB_OFFSET: u16 = 0x0201;
const TAG_THUMB_LEN: u16 = 0x0202;
const TAG_STRIP_OFFSETS: u16 = 0x0111;

/// What a photo tool needs from EXIF.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Facts {
    pub taken: Option<Taken>,
    pub make: Option<String>,
    pub model: Option<String>,
    pub orientation: Option<u16>,
    /// (x, y) dots per unit and the unit (1 none, 2 inch, 3 cm; absent = 2).
    pub resolution: Option<(f64, f64, u16)>,
    /// A GPS IFD with at least one tag other than GPSVersionID.
    pub gps: bool,
    pub gps_pos: Option<(f64, f64)>,
    pub thumbnail: bool,
}

#[derive(Clone, Copy, Debug)]
struct Entry {
    /// Offset of the 12-byte entry.
    pos: usize,
    tag: u16,
    typ: u16,
    count: u32,
    /// Offset of the value bytes (inline: pos + 8).
    val: usize,
    /// Value size in bytes; `None` for an unknown type or an overflowing size.
    size: Option<usize>,
}

#[derive(Clone, Copy)]
pub(crate) struct Tiff<'a> {
    d: &'a [u8],
    be: bool,
}

fn type_size(t: u16) -> Option<usize> {
    Some(match t {
        1 | 2 | 6 | 7 => 1,
        3 | 8 => 2,
        4 | 9 | 11 | 13 => 4,
        5 | 10 | 12 => 8,
        _ => return None,
    })
}

impl<'a> Tiff<'a> {
    /// `d` starts at the byte-order mark (`II*\0` or `MM\0*`).
    pub(crate) fn new(d: &'a [u8]) -> Option<Self> {
        let be = match d.get(0..4)? {
            b"II*\0" => false,
            b"MM\0*" => true,
            _ => return None,
        };
        Some(Tiff { d, be })
    }
    fn u16(&self, o: usize) -> Option<u16> {
        let b = self.d.get(o..o.checked_add(2)?)?;
        Some(if self.be { u16::from_be_bytes([b[0], b[1]]) } else { u16::from_le_bytes([b[0], b[1]]) })
    }
    fn u32(&self, o: usize) -> Option<u32> {
        let b = self.d.get(o..o.checked_add(4)?)?;
        let a = [b[0], b[1], b[2], b[3]];
        Some(if self.be { u32::from_be_bytes(a) } else { u32::from_le_bytes(a) })
    }
    fn first_ifd(&self) -> Option<usize> {
        Some(self.u32(4)? as usize)
    }
    /// Entries of the directory at `off` and the offset of its next-IFD field.
    /// A directory that does not fit is rejected whole.
    fn ifd(&self, off: usize) -> Option<(Vec<Entry>, usize)> {
        let n = self.u16(off)? as usize;
        let table_end = off.checked_add(2 + 12 * n)?;
        if table_end > self.d.len() || off < 8 {
            return None;
        }
        let mut v = Vec::with_capacity(n);
        for i in 0..n {
            let pos = off + 2 + 12 * i;
            let tag = self.u16(pos)?;
            let typ = self.u16(pos + 2)?;
            let count = self.u32(pos + 4)?;
            let size = type_size(typ).and_then(|s| s.checked_mul(count as usize));
            let val = match size {
                Some(s) if s <= 4 => pos + 8,
                _ => self.u32(pos + 8)? as usize,
            };
            v.push(Entry { pos, tag, typ, count, val, size });
        }
        Some((v, table_end))
    }
    /// The value bytes of an entry when they lie inside the block.
    fn value(&self, e: &Entry) -> Option<&'a [u8]> {
        let s = e.size?;
        self.d.get(e.val..e.val.checked_add(s)?)
    }
    fn short(&self, e: &Entry) -> Option<u16> {
        match (e.typ, e.count) {
            (3, c) if c >= 1 => self.u16(e.val),
            (4, c) if c >= 1 => self.u32(e.val).and_then(|x| u16::try_from(x).ok()),
            _ => None,
        }
    }
    fn long(&self, e: &Entry) -> Option<u32> {
        match (e.typ, e.count) {
            (4 | 13, c) if c >= 1 => self.u32(e.val),
            (3, c) if c >= 1 => self.u16(e.val).map(u32::from),
            _ => None,
        }
    }
    fn rational(&self, e: &Entry, i: usize) -> Option<f64> {
        if e.typ != 5 || (e.count as usize) <= i {
            return None;
        }
        self.value(e)?;
        let n = self.u32(e.val + 8 * i)?;
        let d = self.u32(e.val + 8 * i + 4)?;
        if d == 0 { None } else { Some(n as f64 / d as f64) }
    }
    fn ascii0(&self, e: &Entry) -> Option<u8> {
        if e.typ != 2 || e.count == 0 {
            return None;
        }
        self.value(e)?.first().copied()
    }

    /// Directory offsets reachable from IFD0: (IFD0, IFD1 chain..., EXIF, GPS, Interop).
    fn walk(&self) -> Walk {
        let mut w = Walk::default();
        let mut next = self.first_ifd();
        let mut chain = 0;
        while let Some(off) = next {
            if off == 0 || w.seen(off) || w.visited.len() >= MAX_IFDS {
                break;
            }
            let Some((es, nf)) = self.ifd(off) else { break };
            w.visited.push(off);
            let idx = chain;
            chain += 1;
            if idx == 0 {
                w.ifd0 = Some((off, es.clone()));
            } else if idx == 1 {
                w.ifd1 = Some((off, es.clone()));
            }
            for e in &es {
                if matches!(e.tag, TAG_EXIF_IFD | TAG_GPS_IFD) {
                    if let Some(p) = self.long(e) {
                        let p = p as usize;
                        if p != 0 && !w.seen(p) && w.visited.len() < MAX_IFDS {
                            if let Some((ses, _)) = self.ifd(p) {
                                w.visited.push(p);
                                if e.tag == TAG_GPS_IFD {
                                    if w.gps.is_none() {
                                        w.gps = Some((p, ses));
                                    }
                                } else {
                                    for se in &ses {
                                        if se.tag == TAG_INTEROP_IFD {
                                            if let Some(q) = self.long(se) {
                                                let q = q as usize;
                                                if q != 0 && !w.seen(q) && w.visited.len() < MAX_IFDS {
                                                    if let Some((qes, _)) = self.ifd(q) {
                                                        w.visited.push(q);
                                                        w.others.push((q, qes));
                                                    }
                                                }
                                            }
                                        }
                                    }
                                    if w.exif.is_none() {
                                        w.exif = Some((p, ses.clone()));
                                    }
                                    w.others.push((p, ses));
                                }
                            }
                        }
                    }
                }
            }
            next = self.u32(nf).map(|x| x as usize);
            if idx >= 2 {
                w.others.push((off, es));
            }
        }
        w
    }

    pub(crate) fn facts(&self) -> Facts {
        let w = self.walk();
        let mut f = Facts::default();
        if let Some((_, es)) = &w.ifd0 {
            let mut x = None;
            let mut y = None;
            let mut unit = 2;
            for e in es {
                match e.tag {
                    TAG_ORIENTATION if f.orientation.is_none() => f.orientation = self.short(e),
                    TAG_XRES => x = self.rational(e, 0),
                    TAG_YRES => y = self.rational(e, 0),
                    TAG_RES_UNIT => unit = self.short(e).unwrap_or(2),
                    _ => {}
                }
            }
            if let Some(x) = x {
                f.resolution = Some((x, y.unwrap_or(x), unit));
            }
        }
        if let Some((_, es)) = &w.ifd1 {
            let off = es.iter().find(|e| e.tag == TAG_THUMB_OFFSET).and_then(|e| self.long(e));
            let len = es.iter().find(|e| e.tag == TAG_THUMB_LEN).and_then(|e| self.long(e));
            let strips = es.iter().any(|e| e.tag == TAG_STRIP_OFFSETS);
            f.thumbnail = matches!((off, len), (Some(_), Some(l)) if l > 0) || strips;
        }
        if let Some((_, es)) = &w.gps {
            f.gps = es.iter().any(|e| e.tag != 0);
            let get = |t: u16| es.iter().find(|e| e.tag == t);
            let coord = |e: Option<&Entry>| -> Option<f64> {
                let e = e?;
                Some(
                    self.rational(e, 0)?
                        + self.rational(e, 1).unwrap_or(0.0) / 60.0
                        + self.rational(e, 2).unwrap_or(0.0) / 3600.0,
                )
            };
            if let (Some(lat), Some(lon)) = (coord(get(2)), coord(get(4))) {
                let s = get(1).and_then(|e| self.ascii0(e)) == Some(b'S');
                let w_ = get(3).and_then(|e| self.ascii0(e)) == Some(b'W');
                f.gps_pos = Some((if s { -lat } else { lat }, if w_ { -lon } else { lon }));
            }
        }
        let none: &[Entry] = &[];
        let ifd0 = w.ifd0.as_ref().map_or(none, |x| &x.1[..]);
        let exif = w.exif.as_ref().map_or(none, |x| &x.1[..]);
        let text = |dirs: [&[Entry]; 2], tag: u16| -> Option<&'a [u8]> {
            dirs.iter().find_map(|es| es.iter().find(|e| e.tag == tag).and_then(|e| self.ascii(e)))
        };
        f.make = text([ifd0, exif], 0x010F).and_then(name);
        f.model = text([ifd0, exif], 0x0110).and_then(name);
        // the first readable of DateTimeOriginal, DateTimeDigitized, DateTime, each with its
        // own OffsetTime* and SubSecTime* partner
        for (tag, off, sub, which) in [
            (0x9003, 0x9011, 0x9291, TakenTag::DateTimeOriginal),
            (0x9004, 0x9012, 0x9292, TakenTag::DateTimeDigitized),
            (0x0132, 0x9010, 0x9290, TakenTag::DateTime),
        ] {
            let dirs = if tag == 0x0132 { [ifd0, exif] } else { [exif, ifd0] };
            let Some((year, month, day, hour, minute, second)) = text(dirs, tag).and_then(datetime) else { continue };
            f.taken = Some(Taken {
                year,
                month,
                day,
                hour,
                minute,
                second,
                subsec_ms: text([exif, ifd0], sub).and_then(subsec),
                offset_min: text([exif, ifd0], off).and_then(offset),
                tag: which,
            });
            break;
        }
        f
    }

    /// ASCII (or byte / undefined) value bytes, as stored.
    fn ascii(&self, e: &Entry) -> Option<&'a [u8]> {
        if !matches!(e.typ, 1 | 2 | 7) || e.count == 0 {
            return None;
        }
        self.value(e)
    }
}

/// Up to the first NUL, without surrounding white space.
fn text_part(b: &[u8]) -> &[u8] {
    let b = &b[..b.iter().position(|&c| c == 0).unwrap_or(b.len())];
    b.trim_ascii()
}

/// Make / Model: text up to the first NUL, trimmed; `None` when empty.
fn name(b: &[u8]) -> Option<String> {
    let t = text_part(b);
    if t.is_empty() { None } else { Some(String::from_utf8_lossy(t).into_owned()) }
}

fn digits(b: &[u8]) -> Option<u32> {
    if b.is_empty() || !b.iter().all(u8::is_ascii_digit) {
        return None;
    }
    Some(b.iter().fold(0u32, |a, &c| a.saturating_mul(10).saturating_add((c - b'0') as u32)))
}

fn days_in_month(y: u16, m: u8) -> u8 {
    match m {
        4 | 6 | 9 | 11 => 30,
        2 if (y % 4 == 0 && y % 100 != 0) || y % 400 == 0 => 29,
        2 => 28,
        _ => 31,
    }
}

/// `YYYY:MM:DD HH:MM:SS` (then only NUL or spaces), a real calendar date and time;
/// `0000:00:00 00:00:00` and blanks are not.
fn datetime(b: &[u8]) -> Option<(u16, u8, u8, u8, u8, u8)> {
    let b = &b[..b.iter().position(|&c| c == 0).unwrap_or(b.len())];
    if b.len() < 19 || !b[19..].iter().all(|&c| c == b' ') {
        return None;
    }
    if b[4] != b':' || b[7] != b':' || b[10] != b' ' || b[13] != b':' || b[16] != b':' {
        return None;
    }
    let y = digits(&b[0..4])? as u16;
    let mo = digits(&b[5..7])? as u8;
    let d = digits(&b[8..10])? as u8;
    let h = digits(&b[11..13])? as u8;
    let mi = digits(&b[14..16])? as u8;
    let s = digits(&b[17..19])? as u8;
    let ok = y >= 1 && (1..=12).contains(&mo) && d >= 1 && d <= days_in_month(y, mo) && h <= 23 && mi <= 59 && s <= 59;
    ok.then_some((y, mo, d, h, mi, s))
}

/// `+HH:MM` / `-HH:MM` as minutes east of UTC.
fn offset(b: &[u8]) -> Option<i16> {
    let t = text_part(b);
    if t.len() != 6 || t[3] != b':' {
        return None;
    }
    let sign = match t[0] {
        b'+' => 1,
        b'-' => -1,
        _ => return None,
    };
    let (h, m) = (digits(&t[1..3])?, digits(&t[4..6])?);
    (h <= 23 && m <= 59).then_some(sign * (h * 60 + m) as i16)
}

/// SubSecTime digits as milliseconds: "5" is 500, "45" 450, "123456" 123.
fn subsec(b: &[u8]) -> Option<u16> {
    let t = text_part(b);
    if t.is_empty() || !t.iter().all(u8::is_ascii_digit) {
        return None;
    }
    let mut ms = 0u16;
    for k in 0..3 {
        ms = ms * 10 + t.get(k).map_or(0, |&c| (c - b'0') as u16);
    }
    Some(ms)
}

#[derive(Default)]
struct Walk {
    visited: Vec<usize>,
    ifd0: Option<(usize, Vec<Entry>)>,
    ifd1: Option<(usize, Vec<Entry>)>,
    exif: Option<(usize, Vec<Entry>)>,
    gps: Option<(usize, Vec<Entry>)>,
    /// EXIF, Interop and IFD2.. directories.
    others: Vec<(usize, Vec<Entry>)>,
}

impl Walk {
    fn seen(&self, off: usize) -> bool {
        self.visited.contains(&off)
    }
}

/// Facts of a TIFF block, `None` when it is not one.
pub(crate) fn facts(d: &[u8]) -> Option<Facts> {
    Some(Tiff::new(d)?.facts())
}

/// Where the JPEG thumbnail of IFD1 lies in the TIFF block `d` (JPEGInterchangeFormat 0x0201
/// and JPEGInterchangeFormatLength 0x0202): `None` when there is none, when it does not start
/// inside the block after the header, or when its first bytes are not a JPEG SOI. A length
/// that runs past the block is cut at the block's end (the bytes the file holds).
pub(crate) fn thumbnail(d: &[u8]) -> Option<core::ops::Range<usize>> {
    let t = Tiff::new(d)?;
    let w = t.walk();
    let (_, es) = w.ifd1.as_ref()?;
    let off = es.iter().find(|e| e.tag == TAG_THUMB_OFFSET).and_then(|e| t.long(e))? as usize;
    let len = es.iter().find(|e| e.tag == TAG_THUMB_LEN).and_then(|e| t.long(e))? as usize;
    if len == 0 || off < 8 || d.get(off..off.checked_add(2)?) != Some(&[0xFF, 0xD8][..]) {
        return None;
    }
    Some(off..off.saturating_add(len).min(d.len()))
}

/// Byte ranges a directory occupies: its table (with the next-IFD field) and its out-of-line values.
fn ranges(t: &Tiff, off: usize, es: &[Entry], out: &mut Vec<(usize, usize)>) {
    let end = (off + 2 + 12 * es.len() + 4).min(t.d.len());
    out.push((off, end));
    for e in es {
        if let Some(s) = e.size {
            if s > 4 {
                let a = e.val.min(t.d.len());
                let b = e.val.saturating_add(s).min(t.d.len());
                if a < b {
                    out.push((a, b));
                }
            }
        }
    }
}

/// Remove the GPS IFD in place: the pointer entry leaves IFD0 (later entries move up,
/// the freed slot is zeroed) and the GPS directory and its values are zeroed, except
/// bytes that another directory also uses. Returns false when there was no GPS pointer.
pub(crate) fn remove_gps(d: &mut [u8]) -> bool {
    let Some(t) = Tiff::new(d) else { return false };
    let w = t.walk();
    let Some((ifd0, es0)) = w.ifd0.clone() else { return false };
    let Some(idx) = es0.iter().position(|e| e.tag == TAG_GPS_IFD) else { return false };
    // what must survive
    let mut keep = Vec::new();
    keep.push((0usize, 8usize));
    let es0_rest: Vec<Entry> = es0.iter().copied().filter(|e| e.tag != TAG_GPS_IFD).collect();
    ranges(&t, ifd0, &es0_rest, &mut keep);
    keep.push((ifd0, (ifd0 + 2 + 12 * es0.len() + 4).min(d.len())));
    if let Some((o, es)) = &w.ifd1 {
        ranges(&t, *o, es, &mut keep);
        let off = es.iter().find(|e| e.tag == TAG_THUMB_OFFSET).and_then(|e| t.long(e));
        let len = es.iter().find(|e| e.tag == TAG_THUMB_LEN).and_then(|e| t.long(e));
        if let (Some(o), Some(l)) = (off, len) {
            let a = (o as usize).min(d.len());
            keep.push((a, a.saturating_add(l as usize).min(d.len())));
        }
    }
    for (o, es) in &w.others {
        ranges(&t, *o, es, &mut keep);
    }
    let mut zero = Vec::new();
    if let Some((g, ges)) = &w.gps {
        ranges(&t, *g, ges, &mut zero);
    }
    let be = t.be;
    // take the entry out of IFD0
    let n = es0.len();
    let table = ifd0 + 2;
    let next_field = table + 12 * n;
    let next: Option<[u8; 4]> = d.get(next_field..next_field + 4).map(|b| [b[0], b[1], b[2], b[3]]);
    d.copy_within(table + 12 * (idx + 1)..table + 12 * n, table + 12 * idx);
    let cnt = (n - 1) as u16;
    d[ifd0..ifd0 + 2].copy_from_slice(&if be { cnt.to_be_bytes() } else { cnt.to_le_bytes() });
    let new_next = table + 12 * (n - 1);
    let clear_end = (next_field + 4).min(d.len());
    for b in &mut d[new_next..clear_end] {
        *b = 0;
    }
    if let Some(nx) = next {
        d[new_next..new_next + 4].copy_from_slice(&nx);
    }
    // zero the GPS data that nothing else shares
    for (a, b) in zero {
        let mut parts = alloc::vec![(a, b)];
        for &(ka, kb) in &keep {
            let mut nxt = Vec::new();
            for (pa, pb) in parts {
                if kb <= pa || ka >= pb {
                    nxt.push((pa, pb));
                } else {
                    if pa < ka {
                        nxt.push((pa, ka));
                    }
                    if kb < pb {
                        nxt.push((kb, pb));
                    }
                }
            }
            parts = nxt;
        }
        for (pa, pb) in parts {
            for x in &mut d[pa..pb] {
                *x = 0;
            }
        }
    }
    true
}

/// A minimal TIFF block holding only the orientation tag (26 bytes).
pub(crate) fn orientation_only(be: bool, orientation: u16) -> Vec<u8> {
    let mut v = Vec::with_capacity(26);
    let w16 = |v: &mut Vec<u8>, x: u16| v.extend_from_slice(&if be { x.to_be_bytes() } else { x.to_le_bytes() });
    let w32 = |v: &mut Vec<u8>, x: u32| v.extend_from_slice(&if be { x.to_be_bytes() } else { x.to_le_bytes() });
    v.extend_from_slice(if be { b"MM\0*" } else { b"II*\0" });
    w32(&mut v, 8);
    w16(&mut v, 1);
    w16(&mut v, TAG_ORIENTATION);
    w16(&mut v, 3);
    w32(&mut v, 1);
    w16(&mut v, orientation);
    w16(&mut v, 0);
    w32(&mut v, 0);
    v
}

/// Big-endian block?
pub(crate) fn is_be(d: &[u8]) -> bool {
    d.starts_with(b"MM")
}

/// Rewrite IFD0 XResolution / YResolution to `dpi`/1 and ResolutionUnit to 2 (inch),
/// in place, where those tags exist with a sane type. Returns true when anything changed.
pub(crate) fn set_resolution(d: &mut [u8], dpi: u16) -> bool {
    let Some(t) = Tiff::new(d) else { return false };
    let Some(off) = t.first_ifd() else { return false };
    let Some((es, _)) = t.ifd(off) else { return false };
    let be = t.be;
    let mut changed = false;
    for e in es {
        match e.tag {
            TAG_XRES | TAG_YRES if e.typ == 5 && e.count >= 1 => {
                if let Some(b) = d.get_mut(e.val..e.val.saturating_add(8)) {
                    let n = dpi as u32;
                    if be {
                        b[0..4].copy_from_slice(&n.to_be_bytes());
                        b[4..8].copy_from_slice(&1u32.to_be_bytes());
                    } else {
                        b[0..4].copy_from_slice(&n.to_le_bytes());
                        b[4..8].copy_from_slice(&1u32.to_le_bytes());
                    }
                    changed = true;
                }
            }
            TAG_RES_UNIT if e.count >= 1 => {
                let b = &mut d[e.pos + 8..e.pos + 12];
                match e.typ {
                    3 => {
                        b[0..2].copy_from_slice(&if be { 2u16.to_be_bytes() } else { 2u16.to_le_bytes() });
                        changed = true;
                    }
                    4 => {
                        b.copy_from_slice(&if be { 2u32.to_be_bytes() } else { 2u32.to_le_bytes() });
                        changed = true;
                    }
                    _ => {}
                }
            }
            _ => {}
        }
    }
    changed
}

/// MPF index: (position of the offset field inside the block, its value) for each
/// MP entry (tag 0xB002 in the first directory), at most 64.
pub(crate) fn mpf_offsets(d: &[u8]) -> Vec<(usize, u32)> {
    let mut v = Vec::new();
    let Some(t) = Tiff::new(d) else { return v };
    let Some(off) = t.first_ifd() else { return v };
    let Some((es, _)) = t.ifd(off) else { return v };
    if let Some(e) = es.iter().find(|e| e.tag == 0xB002 && e.typ == 7) {
        if t.value(e).is_some() {
            for i in 0..(e.count as usize / 16).min(64) {
                let pos = e.val + 16 * i + 8;
                if let Some(x) = t.u32(pos) {
                    v.push((pos, x));
                }
            }
        }
    }
    v
}
