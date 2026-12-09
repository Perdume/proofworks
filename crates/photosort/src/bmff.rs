//! ISO base media files (ISO/IEC 14496-12): HEIC/HEIF/AVIF photos and
//! MP4/MOV/3GP videos.
//!
//! - HEIF/AVIF: recognised by brand here; jpegmeta reads their EXIF item
//!   (`iinf` + `iloc`, in the file or in `idat`) and orientation.
//! - Video: `moov/mvhd` creation time (seconds since 1904-01-01 UTC), the
//!   QuickTime metadata `moov/meta` (`keys` + `ilst`:
//!   `com.apple.quicktime.creationdate`, `.make`, `.model`, written by iPhones
//!   with the local offset), and the user data `moov/udta` (`©day`, `©mak`,
//!   `©mod`, as QuickTime text atoms or an iTunes-style `meta/ilst`).
//!
//! Every read goes through [`Src`], which holds the parts of the file the
//! caller has supplied. A read outside them returns [`Need`]: the caller (the
//! web page reading a `File` by slices, or the command line) fetches that
//! range and calls again. A phone video keeps `moov` after a multi-gigabyte
//! `mdat`, so it takes three rounds of small reads instead of the whole file.

use crate::when::{DateTime, parse_iso};

/// A byte range the caller has to supply: `(offset, length)`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Need(pub u64, pub u64);

/// The parts of a file supplied so far.
pub struct Src<'a> {
    /// The file's full size.
    pub size: u64,
    /// `(offset, bytes)` pieces, in any order.
    pub pieces: Vec<(u64, &'a [u8])>,
}

/// Upper bound on one box read in full (`moov` of an hour of 4K video is a
/// few tens of MB of sample tables; a HEIF `meta` a few KB).
pub const MAX_READ: u64 = 64 << 20;
/// Upper bound on boxes visited at one level.
const MAX_BOXES: usize = 4096;

impl<'a> Src<'a> {
    /// `len` bytes at `off`: `Ok(None)` when the file is shorter (a cut file),
    /// `Err(Need)` when that range has not been supplied.
    pub fn get(&self, off: u64, len: u64) -> Result<Option<&'a [u8]>, Need> {
        let Some(end) = off.checked_add(len) else {
            return Ok(None);
        };
        if end > self.size {
            return Ok(None);
        }
        for &(o, b) in &self.pieces {
            if o <= off && end <= o + b.len() as u64 {
                let s = (off - o) as usize;
                return Ok(Some(&b[s..s + len as usize]));
            }
        }
        Err(Need(off, len))
    }
}

/// A box header.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BoxH {
    /// Four-character type.
    pub typ: [u8; 4],
    /// Offset of the header.
    pub start: u64,
    /// Offset of the body (after size, type and any 64-bit size).
    pub body: u64,
    /// Offset just past the box (clamped to its parent).
    pub end: u64,
}

/// The box header at `off` inside a parent ending at `end`.
pub fn header(src: &Src, off: u64, end: u64) -> Result<Option<BoxH>, Need> {
    if off.checked_add(8).is_none_or(|e| e > end) {
        return Ok(None);
    }
    let Some(h) = src.get(off, 8)? else {
        return Ok(None);
    };
    let size = u32::from_be_bytes([h[0], h[1], h[2], h[3]]) as u64;
    let typ = [h[4], h[5], h[6], h[7]];
    let (body, size) = match size {
        0 => (off + 8, end - off),
        1 => {
            if off + 16 > end {
                return Ok(None);
            }
            let Some(l) = src.get(off + 8, 8)? else {
                return Ok(None);
            };
            (off + 16, u64::from_be_bytes(l.try_into().unwrap()))
        }
        s => (off + 8, s),
    };
    if size < body - off {
        return Ok(None);
    }
    Ok(Some(BoxH {
        typ,
        start: off,
        body,
        end: off.saturating_add(size).min(end),
    }))
}

/// The boxes inside `[from, end)`, in order.
pub fn children(src: &Src, from: u64, end: u64) -> Result<Vec<BoxH>, Need> {
    let mut v = Vec::new();
    let mut at = from;
    while v.len() < MAX_BOXES {
        let Some(b) = header(src, at, end)? else {
            break;
        };
        at = b.end;
        let stop = b.end <= b.start;
        v.push(b);
        if stop || at >= end {
            break;
        }
    }
    Ok(v)
}

/// What the container is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Brand {
    /// HEIF image (HEIC, AVIF, ...).
    Heif,
    /// Canon CR3 raw (a photo with no times read here).
    Cr3,
    /// A movie (MP4, MOV, 3GP, M4V, ...).
    Movie,
}

/// Classify a file whose first bytes are an ISO base media box, or `None`.
pub fn brand(head: &[u8]) -> Option<Brand> {
    if head.len() < 12 {
        return None;
    }
    let typ = &head[4..8];
    if typ == b"ftyp" {
        let major = &head[8..12];
        let size = u32::from_be_bytes([head[0], head[1], head[2], head[3]]) as usize;
        let mut brands = vec![major];
        let mut i = 16;
        while i + 4 <= size.min(head.len()) && brands.len() < 64 {
            brands.push(&head[i..i + 4]);
            i += 4;
        }
        const HEIF: [&[u8]; 11] = [
            b"heic", b"heix", b"hevc", b"hevx", b"heim", b"heis", b"hevm", b"hevs", b"avif",
            b"avis", b"mif1",
        ];
        if major == b"crx " {
            return Some(Brand::Cr3);
        }
        if HEIF.contains(&major)
            || (major != b"qt  " && brands.iter().any(|b| HEIF[..10].contains(b)))
        {
            return Some(Brand::Heif);
        }
        if brands.iter().any(|b| *b == b"msf1" || *b == b"mif1")
            && !brands.iter().any(|b| movie_brand(b))
        {
            return Some(Brand::Heif);
        }
        return Some(Brand::Movie);
    }
    // QuickTime files from before ftyp start with any of these
    if matches!(
        typ,
        b"moov" | b"mdat" | b"wide" | b"free" | b"skip" | b"pnot"
    ) {
        let size = u32::from_be_bytes([head[0], head[1], head[2], head[3]]);
        if size == 1 || size >= 8 {
            return Some(Brand::Movie);
        }
    }
    None
}

fn movie_brand(b: &[u8]) -> bool {
    matches!(
        b,
        b"isom"
            | b"iso2"
            | b"iso4"
            | b"iso5"
            | b"iso6"
            | b"mp41"
            | b"mp42"
            | b"qt  "
            | b"M4V "
            | b"avc1"
            | b"3gp4"
            | b"3gp5"
            | b"3gp6"
            | b"3g2a"
            | b"MSNV"
            | b"XAVC"
    )
}

fn be(b: &[u8]) -> u64 {
    b.iter().fold(0u64, |a, &x| (a << 8) | x as u64)
}

/// What a movie says about when and with what it was made.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct VideoMeta {
    /// `mvhd` creation time in Unix seconds (UTC); `None` when zero or absent.
    pub mvhd_unix: Option<i64>,
    /// `com.apple.quicktime.creationdate`: local time, milliseconds, offset.
    pub creationdate: Option<(DateTime, Option<u16>, Option<i16>)>,
    /// `©day` with a time of day.
    pub day: Option<(DateTime, Option<u16>, Option<i16>)>,
    /// Make (`com.apple.quicktime.make` or `©mak`).
    pub make: Option<String>,
    /// Model (`com.apple.quicktime.model` or `©mod`).
    pub model: Option<String>,
}

/// Seconds from 1904-01-01 (the QuickTime epoch) to 1970-01-01.
pub const EPOCH_1904: i64 = 2_082_844_800;

/// Read the times and camera of a movie.
pub fn video_meta(src: &Src) -> Result<VideoMeta, Need> {
    let top = children(src, 0, src.size)?;
    let mut out = VideoMeta::default();
    let Some(moov) = top.iter().find(|b| &b.typ == b"moov") else {
        return Ok(out);
    };
    let len = moov.end - moov.start;
    if len > MAX_READ {
        return Ok(out);
    }
    let Some(m) = src.get(moov.start, len)? else {
        return Ok(out);
    };
    let msrc = Src {
        size: m.len() as u64,
        pieces: vec![(0, m)],
    };
    let Ok(Some(mh)) = header(&msrc, 0, m.len() as u64) else {
        return Ok(out);
    };
    let kids = children(&msrc, mh.body, mh.end).unwrap_or_default();
    let body = |b: &BoxH| &m[b.body as usize..b.end as usize];
    if let Some(mv) = kids.iter().find(|b| &b.typ == b"mvhd") {
        let b = body(mv);
        let t = match b.first() {
            Some(1) if b.len() >= 12 => be(&b[4..12]),
            Some(0) if b.len() >= 8 => be(&b[4..8]),
            _ => 0,
        };
        if t != 0 && t < i64::MAX as u64 {
            let unix = t as i64 - EPOCH_1904;
            if DateTime::from_unix(unix).is_some_and(|d| d.year >= 1980) {
                out.mvhd_unix = Some(unix);
            }
        }
    }
    if let Some(meta) = kids.iter().find(|b| &b.typ == b"meta") {
        qt_meta(&msrc, m, meta, &mut out);
    }
    if let Some(udta) = kids.iter().find(|b| &b.typ == b"udta") {
        for u in children(&msrc, udta.body, udta.end).unwrap_or_default() {
            let b = body(&u);
            match &u.typ {
                b"\xa9day" | b"\xa9mak" | b"\xa9mod" => {
                    // QuickTime user data text: u16 length, u16 language, text
                    if b.len() >= 4 {
                        let n = (be(&b[..2]) as usize).min(b.len() - 4);
                        user_text(&u.typ, &b[4..4 + n], &mut out);
                    }
                }
                b"meta" => qt_meta(&msrc, m, &u, &mut out),
                _ => {}
            }
        }
    }
    Ok(out)
}

fn user_text(typ: &[u8; 4], v: &[u8], out: &mut VideoMeta) {
    let s = || {
        let t = String::from_utf8_lossy(v);
        let t = t.trim_matches(|c: char| c == '\0' || c.is_whitespace());
        (!t.is_empty()).then(|| t.chars().take(64).collect::<String>())
    };
    // the first of each wins
    match typ {
        b"\xa9day" if out.day.is_none() => out.day = parse_iso(v),
        b"\xa9mak" if out.make.is_none() => out.make = s(),
        b"\xa9mod" if out.model.is_none() => out.model = s(),
        _ => {}
    }
}

/// A `meta` box: QuickTime style (`hdlr` mdta + `keys` + `ilst` of numbered
/// items) or iTunes style (full box, `ilst` of `©day`-like items).
fn qt_meta(src: &Src, m: &[u8], meta: &BoxH, out: &mut VideoMeta) {
    // QuickTime's meta has no version/flags; ISO's has 4 bytes. Look for hdlr at both.
    let at = |o: u64| m.get(o as usize + 4..o as usize + 8) == Some(b"hdlr");
    let from = if at(meta.body) {
        meta.body
    } else if at(meta.body + 4) {
        meta.body + 4
    } else {
        return;
    };
    let kids = children(src, from, meta.end).unwrap_or_default();
    let body = |b: &BoxH| &m[b.body as usize..b.end as usize];
    let mut keys: Vec<&[u8]> = Vec::new();
    if let Some(k) = kids.iter().find(|b| &b.typ == b"keys") {
        let b = body(k);
        let mut i = 8; // version, flags, entry count
        while i + 8 <= b.len() && keys.len() < 4096 {
            let n = be(&b[i..i + 4]) as usize;
            if n < 8 || i + n > b.len() {
                break;
            }
            keys.push(&b[i + 8..i + n]);
            i += n;
        }
    }
    let Some(ilst) = kids.iter().find(|b| &b.typ == b"ilst") else {
        return;
    };
    for item in children(src, ilst.body, ilst.end).unwrap_or_default() {
        // the value: first `data` box inside the item
        let Some(data) = children(src, item.body, item.end)
            .unwrap_or_default()
            .into_iter()
            .find(|b| &b.typ == b"data")
        else {
            continue;
        };
        let d = body(&data);
        if d.len() < 8 || d[0] != 0 || be(&d[1..4]) != 1 {
            continue; // not UTF-8 text
        }
        let v = &d[8..];
        let idx = be(&item.typ) as usize;
        let name: &[u8] = if idx >= 1 && idx <= keys.len() {
            keys[idx - 1]
        } else {
            &item.typ
        };
        match name {
            b"com.apple.quicktime.creationdate" => {
                if out.creationdate.is_none() {
                    out.creationdate = parse_iso(v);
                }
            }
            b"com.apple.quicktime.make" => user_text(b"\xa9mak", v, out),
            b"com.apple.quicktime.model" => user_text(b"\xa9mod", v, out),
            b"\xa9day" | b"\xa9mak" | b"\xa9mod" => user_text(&item.typ, v, out),
            _ => {}
        }
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    pub fn bx(typ: &[u8; 4], body: &[u8]) -> Vec<u8> {
        let mut v = ((body.len() + 8) as u32).to_be_bytes().to_vec();
        v.extend_from_slice(typ);
        v.extend_from_slice(body);
        v
    }
    pub fn full(typ: &[u8; 4], ver: u8, body: &[u8]) -> Vec<u8> {
        let mut b = vec![ver, 0, 0, 0];
        b.extend_from_slice(body);
        bx(typ, &b)
    }
    fn cat(parts: &[Vec<u8>]) -> Vec<u8> {
        parts.concat()
    }

    /// An iPhone-like MOV: ftyp, wide, mdat (`gap` bytes), moov with mvhd and keys/ilst.
    pub fn mov(gap: usize, mvhd_1904: u32, creation: Option<&str>) -> Vec<u8> {
        let mut mv = vec![0u8; 96];
        mv[0..4].copy_from_slice(&mvhd_1904.to_be_bytes());
        mv[4..8].copy_from_slice(&mvhd_1904.to_be_bytes());
        let mut moov = vec![full(b"mvhd", 0, &mv)];
        if let Some(c) = creation {
            let mut hd = vec![0u8; 8];
            hd.extend_from_slice(b"mdta");
            hd.extend_from_slice(&[0; 13]);
            let key = |k: &[u8]| {
                let mut v = ((k.len() + 8) as u32).to_be_bytes().to_vec();
                v.extend_from_slice(b"mdta");
                v.extend_from_slice(k);
                v
            };
            let mut keys = 2u32.to_be_bytes().to_vec();
            keys.extend(key(b"com.apple.quicktime.make"));
            keys.extend(key(b"com.apple.quicktime.creationdate"));
            let data = |s: &[u8]| {
                let mut d = vec![0, 0, 0, 1, 0, 0, 0, 0];
                d.extend_from_slice(s);
                bx(b"data", &d)
            };
            let ilst = cat(&[
                bx(&1u32.to_be_bytes(), &data(b"Apple")),
                bx(&2u32.to_be_bytes(), &data(c.as_bytes())),
            ]);
            moov.push(bx(
                b"meta",
                &cat(&[
                    bx(b"hdlr", &hd),
                    full(b"keys", 0, &keys),
                    bx(b"ilst", &ilst),
                ]),
            ));
        }
        let mut ftyp = b"qt  ".to_vec();
        ftyp.extend_from_slice(&[0, 0, 0, 0]);
        ftyp.extend_from_slice(b"qt  ");
        cat(&[
            bx(b"ftyp", &ftyp),
            bx(b"wide", &[]),
            bx(b"mdat", &vec![0x55; gap]),
            bx(b"moov", &moov.concat()),
        ])
    }

    /// Run `f` the way the page does: start with the first `head` bytes,
    /// supply each needed range, count the rounds.
    pub fn rounds<T>(d: &[u8], head: usize, f: impl Fn(&Src) -> Result<T, Need>) -> (T, usize) {
        let mut have: Vec<(u64, Vec<u8>)> = vec![(0, d[..head.min(d.len())].to_vec())];
        for round in 1..=16 {
            let src = Src {
                size: d.len() as u64,
                pieces: have.iter().map(|(o, b)| (*o, b.as_slice())).collect(),
            };
            match f(&src) {
                Ok(t) => return (t, round),
                Err(Need(o, l)) => have.push((o, d[o as usize..(o + l) as usize].to_vec())),
            }
        }
        panic!("more than 16 rounds")
    }

    #[test]
    fn iphone_mov_in_three_rounds() {
        // 2026-03-02 05:31:00 UTC; creationdate local 14:31:00+09:00
        let t = (DateTime::new(2026, 3, 2, 5, 31, 0).unwrap().to_unix() + EPOCH_1904) as u32;
        let d = mov(300_000, t, Some("2026-03-02T14:31:00+0900"));
        assert_eq!(brand(&d), Some(Brand::Movie));
        let (v, n) = rounds(&d, 4096, video_meta);
        assert_eq!(n, 3, "head, moov header, moov");
        assert_eq!(v.mvhd_unix, Some(t as i64 - EPOCH_1904));
        let (at, ms, off) = v.creationdate.unwrap();
        assert_eq!(
            (at.display().as_str(), ms, off),
            ("2026-03-02 14:31:00", None, Some(540))
        );
        assert_eq!(v.make.as_deref(), Some("Apple"));
        // the whole file at once: one round
        assert_eq!(rounds(&d, d.len(), video_meta).1, 1);
    }

    #[test]
    fn mvhd_zero_and_cut_files() {
        let d = mov(10, 0, None);
        assert_eq!(rounds(&d, d.len(), video_meta).0, VideoMeta::default());
        for cut in 0..d.len() {
            let _ = rounds(&d[..cut], cut, video_meta);
        }
    }

    pub fn heic(exif_tiff: &[u8], in_idat: bool) -> Vec<u8> {
        let mut ftyp = b"heic".to_vec();
        ftyp.extend_from_slice(&[0, 0, 0, 0]);
        ftyp.extend_from_slice(b"mif1heic");
        let ftyp = bx(b"ftyp", &ftyp);
        let mut exif_item = 6u32.to_be_bytes().to_vec();
        exif_item.extend_from_slice(b"Exif\0\0");
        exif_item.extend_from_slice(exif_tiff);
        let infe = |id: u16, t: &[u8; 4]| {
            let mut b = id.to_be_bytes().to_vec();
            b.extend_from_slice(&[0, 0]);
            b.extend_from_slice(t);
            b.push(0);
            full(b"infe", 2, &b)
        };
        let mut iinf = 2u16.to_be_bytes().to_vec();
        iinf.extend(infe(1, b"hvc1"));
        iinf.extend(infe(2, b"Exif"));
        let hdlr = full(
            b"hdlr",
            0,
            &[
                0, 0, 0, 0, b'p', b'i', b'c', b't', 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0,
            ],
        );
        let build = |exif_off: u32| {
            // iloc v1: offset 4, length 4, base 0, index 0
            let mut l = vec![0x44, 0x00];
            l.extend_from_slice(&2u16.to_be_bytes());
            for (id, method, off, len) in [
                (1u16, 0u16, 0u32, 16u32),
                (
                    2,
                    if in_idat { 1 } else { 0 },
                    exif_off,
                    exif_item.len() as u32,
                ),
            ] {
                l.extend_from_slice(&id.to_be_bytes());
                l.extend_from_slice(&method.to_be_bytes());
                l.extend_from_slice(&0u16.to_be_bytes());
                l.extend_from_slice(&1u16.to_be_bytes());
                l.extend_from_slice(&off.to_be_bytes());
                l.extend_from_slice(&len.to_be_bytes());
            }
            let mut parts = vec![
                hdlr.clone(),
                full(b"pitm", 0, &1u16.to_be_bytes()),
                full(b"iinf", 0, &iinf),
                full(b"iloc", 1, &l),
            ];
            if in_idat {
                parts.push(bx(b"idat", &exif_item));
            }
            full(b"meta", 0, &parts.concat())
        };
        let probe = build(0);
        let mdat_body_at = (ftyp.len() + probe.len() + 8) as u32;
        let meta = build(if in_idat { 0 } else { mdat_body_at + 16 });
        let mut mdat = vec![0xAB; 16];
        if !in_idat {
            mdat.extend_from_slice(&exif_item);
        }
        cat(&[ftyp, meta, bx(b"mdat", &mdat)])
    }

    #[test]
    fn brands() {
        let f = |major: &[u8; 4], compat: &[u8]| {
            let mut b = major.to_vec();
            b.extend_from_slice(&[0, 0, 0, 0]);
            b.extend_from_slice(compat);
            bx(b"ftyp", &b)
        };
        assert_eq!(brand(&f(b"isom", b"isomiso2avc1mp41")), Some(Brand::Movie));
        assert_eq!(brand(&f(b"mp42", b"mp42isom")), Some(Brand::Movie));
        assert_eq!(brand(&f(b"mif1", b"mif1heic")), Some(Brand::Heif));
        assert_eq!(brand(&f(b"avif", b"avifmif1")), Some(Brand::Heif));
        assert_eq!(brand(&f(b"crx ", b"crx isom")), Some(Brand::Cr3));
        assert_eq!(brand(&bx(b"mdat", &[0; 8])), Some(Brand::Movie));
        assert_eq!(brand(b"\xff\xd8\xff\xe0\0\x10JFIF\0\x01"), None);
    }
}
