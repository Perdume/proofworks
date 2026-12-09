//! JPEG: marker walk (SOI .. EOI, entropy-coded data skipped), metadata
//! classification, removal and JFIF density.
use crate::tiff;
use crate::{
    Dpi, DpiSource, Error, ExifMode, Format, Id, Info, Kind, Seg, StripOptions, Stripped, Warning, contains, find,
    push, xmp_has_gps,
};
use alloc::vec::Vec;

const XMP_STD: &[u8] = b"http://ns.adobe.com/xap/1.0/\0";
const XMP_EXT: &[u8] = b"http://ns.adobe.com/xmp/extension/\0";
/// Warnings kept per file (junk runs can repeat).
const MAX_WARNINGS: usize = 64;
/// Embedded images looked at in a trailer.
const MAX_TRAILER_IMAGES: usize = 16;

fn be16(d: &[u8], o: usize) -> u16 {
    u16::from_be_bytes([d[o], d[o + 1]])
}

fn classify(m: u8, pl: &[u8]) -> Kind {
    match m {
        0xE0 if pl.starts_with(b"JFIF\0") => Kind::Density,
        0xE1 if pl.starts_with(b"Exif\0") => Kind::Exif,
        0xE1 if pl.starts_with(XMP_STD) || pl.starts_with(XMP_EXT) => Kind::Xmp,
        0xE2 if pl.starts_with(b"ICC_PROFILE\0") => Kind::Icc,
        0xE2 if pl.starts_with(b"MPF\0") => Kind::Mpf,
        0xED => Kind::Iptc,
        0xEE if pl.starts_with(b"Adobe") => Kind::Color,
        0xE0..=0xEF => Kind::Other,
        0xFE => Kind::Comment,
        _ => Kind::Image,
    }
}

/// Offset of the first byte after the entropy-coded data that starts at `from`:
/// the first `0xFF` of a marker that is not stuffing (`FF 00`) or RSTn, fill bytes included.
fn scan_entropy(d: &[u8], from: usize) -> usize {
    let n = d.len();
    let mut q = from;
    loop {
        match d.get(q..).and_then(|t| t.iter().position(|&b| b == 0xFF)) {
            None => return n,
            Some(k) => q += k,
        }
        let mut r = q + 1;
        while r < n && d[r] == 0xFF {
            r += 1;
        }
        if r >= n {
            return n;
        }
        let b = d[r];
        if b == 0 || (0xD0..=0xD7).contains(&b) {
            q = r + 1;
            continue;
        }
        return q;
    }
}

/// Start and end of the payload (after the 2-byte length) of a marker segment.
fn payload_range(d: &[u8], s: &Seg) -> (usize, usize) {
    let mut p = s.offset;
    while d[p] == 0xFF {
        p += 1;
    }
    p += 1;
    let len = be16(d, p) as usize;
    (p + 2, p + len)
}

fn warn(info: &mut Info, w: Warning) {
    if info.warnings.len() < MAX_WARNINGS && !(w == Warning::Truncated && info.warnings.contains(&w)) {
        info.warnings.push(w);
    }
}

/// Grow the previous segment over bytes that are not a marker (libjpeg skips them).
fn attach(info: &mut Info, from: usize, to: usize) {
    if let Some(s) = info.segments.last_mut() {
        s.len += to - from;
    }
    warn(info, Warning::Junk { offset: from, len: to - from });
}

/// `depth` 0 also looks inside the data after EOI for location data.
pub(crate) fn inspect(d: &[u8], depth: u8, prefix: bool) -> Result<Info, Error> {
    let n = d.len();
    if n < 2 || d[0] != 0xFF || d[1] != 0xD8 {
        return Err(Error::UnknownFormat);
    }
    let mut info = crate::basic(d, Format::Jpeg);
    push(&mut info.segments, Kind::Header, Id::Marker(0xD8), 0, 2)?;
    let mut p = 2;
    let mut eoi = false;
    let mut sof = false;
    let mut exif_read = false;
    let mut jfif_dpi = None;
    let mut exif_dpi = None;
    let mut mpf_targets = Vec::new();
    while p < n {
        if d[p] != 0xFF {
            let q = d[p..].iter().position(|&b| b == 0xFF).map_or(n, |k| p + k);
            attach(&mut info, p, q);
            p = q;
            continue;
        }
        let start = p;
        while p < n && d[p] == 0xFF {
            p += 1;
        }
        if p >= n {
            attach(&mut info, start, n);
            break;
        }
        let m = d[p];
        p += 1;
        match m {
            0x00 => {
                attach(&mut info, start, p);
                continue;
            }
            0xD8 => return Err(Error::Corrupt("second SOI marker")),
            0xD9 => {
                push(&mut info.segments, Kind::Image, Id::Marker(m), start, p - start)?;
                eoi = true;
                break;
            }
            0x01 | 0xD0..=0xD7 => {
                push(&mut info.segments, Kind::Image, Id::Marker(m), start, p - start)?;
                continue;
            }
            _ => {}
        }
        if p + 2 > n {
            if prefix {
                push(&mut info.segments, classify(m, &[]), Id::Marker(m), start, n - start)?;
                break;
            }
            return Err(Error::Truncated("marker segment length"));
        }
        let len = be16(d, p) as usize;
        if len < 2 {
            return Err(Error::Corrupt("marker segment length below 2"));
        }
        let end = p + len;
        if end > n {
            if prefix {
                push(&mut info.segments, classify(m, &d[p + 2..]), Id::Marker(m), start, n - start)?;
                break;
            }
            return Err(Error::Truncated("marker segment"));
        }
        let pl = &d[p + 2..end];
        let kind = classify(m, pl);
        let mut seg_end = end;
        match m {
            0xC0..=0xCF if !matches!(m, 0xC4 | 0xC8 | 0xCC) => {
                if !sof {
                    if pl.len() < 6 {
                        return Err(Error::Corrupt("SOF segment too short"));
                    }
                    info.height = be16(pl, 1) as u32;
                    info.width = be16(pl, 3) as u32;
                    info.components = pl[5];
                    info.progressive = matches!(m, 0xC2 | 0xC6 | 0xCA | 0xCE);
                    sof = true;
                }
            }
            0xDA => {
                seg_end = scan_entropy(d, end);
                if seg_end == n {
                    warn(&mut info, Warning::Truncated);
                }
            }
            0xE0 if kind == Kind::Density && jfif_dpi.is_none() && pl.len() >= 12 => {
                let (x, y) = (be16(pl, 8) as f64, be16(pl, 10) as f64);
                jfif_dpi = match pl[7] {
                    1 => Some((x, y)),
                    2 => Some((x * 2.54, y * 2.54)),
                    _ => None,
                };
            }
            0xE1 if kind == Kind::Exif && exif_read => {
                // a second EXIF block: only its location matters
                info.has_gps |= pl.get(6..).and_then(tiff::facts).is_some_and(|f| f.gps);
            }
            0xE1 if kind == Kind::Exif => {
                exif_read = true;
                match pl.get(6..).and_then(tiff::facts) {
                    Some(f) => {
                        exif_dpi = f.resolution.map(|(x, y, u)| if u == 3 { (x * 2.54, y * 2.54) } else { (x, y) });
                        crate::apply_exif(&mut info, f);
                    }
                    None => warn(&mut info, Warning::BadExif { offset: start }),
                }
            }
            0xE1 if kind == Kind::Xmp => info.has_gps |= xmp_has_gps(pl),
            0xE2 if kind == Kind::Mpf => {
                let base = p + 2 + 4;
                for (_, v) in tiff::mpf_offsets(&pl[4..]) {
                    if v != 0 {
                        mpf_targets.push(base.saturating_add(v as usize));
                    }
                }
            }
            _ => {}
        }
        push(&mut info.segments, kind, Id::Marker(m), start, seg_end - start)?;
        p = seg_end;
    }
    if !eoi {
        warn(&mut info, Warning::Truncated);
    } else if p < n {
        push(&mut info.segments, Kind::Trailer, Id::Trailer, p, n - p)?;
        if depth == 0 && !info.has_gps {
            info.has_gps = trailer_has_gps(d, p, &mpf_targets);
        }
    }
    info.dpi = jfif_dpi.map(|(x, y)| Dpi { x, y, source: DpiSource::Jfif }).or(exif_dpi.map(|(x, y)| Dpi {
        x,
        y,
        source: DpiSource::Exif,
    }));
    Ok(info)
}

/// Location data after EOI: XMP GPS properties, a QuickTime `©xyz` atom (motion-photo
/// video), or an embedded JPEG (found through MPF or by its SOI) whose EXIF has GPS.
pub(crate) fn trailer_has_gps(d: &[u8], start: usize, mpf: &[usize]) -> bool {
    let t = &d[start..];
    if xmp_has_gps(t) || contains(t, b"\xA9xyz") {
        return true;
    }
    let mut cands: Vec<usize> = mpf.iter().copied().filter(|&a| a >= start && a < d.len()).collect();
    let mut from = 0;
    while cands.len() < 2 * MAX_TRAILER_IMAGES {
        match find(t, b"\xFF\xD8\xFF", from) {
            Some(k) => {
                cands.push(start + k);
                from = k + 1;
            }
            None => break,
        }
    }
    cands.sort_unstable();
    cands.dedup();
    cands.iter().take(MAX_TRAILER_IMAGES).any(|&c| inspect(&d[c..], 1, false).is_ok_and(|i| i.has_gps))
}

pub(crate) fn strip(d: &[u8], info: &Info, opts: &StripOptions) -> Result<Stripped, Error> {
    let mut r =
        Stripped { data: Vec::with_capacity(d.len()), removed: Vec::new(), edited: Vec::new(), notices: Vec::new() };
    let out = &mut r.data;
    let mut orientation_written = false;
    // (input TIFF start, output TIFF start, TIFF length) of each kept MPF segment
    let mut mpf_kept = Vec::new();
    let mut trailer_in_out = None;
    for s in &info.segments {
        let bytes = &d[s.offset..s.offset + s.len];
        match s.kind {
            Kind::Exif => match opts.exif {
                ExifMode::Keep => out.extend_from_slice(bytes),
                ExifMode::Remove => r.removed.push(*s),
                ExifMode::RemoveGps => {
                    let (a, b) = payload_range(d, s);
                    if d.get(a + 6..b).and_then(tiff::facts).is_none() {
                        r.removed.push(*s);
                        continue;
                    }
                    let at = out.len();
                    out.extend_from_slice(bytes);
                    let t0 = at + (a + 6 - s.offset);
                    let t1 = at + (b - s.offset);
                    if tiff::remove_gps(&mut out[t0..t1]) {
                        r.edited.push(*s);
                    }
                }
                ExifMode::OrientationOnly => {
                    let (a, b) = payload_range(d, s);
                    match info.orientation {
                        Some(o) if o != 1 && !orientation_written => {
                            let be = d.get(a + 6..b).is_some_and(tiff::is_be);
                            let t = tiff::orientation_only(be, o);
                            out.extend_from_slice(&[0xFF, 0xE1]);
                            out.extend_from_slice(&((2 + 6 + t.len()) as u16).to_be_bytes());
                            out.extend_from_slice(b"Exif\0\0");
                            out.extend_from_slice(&t);
                            orientation_written = true;
                            r.edited.push(*s);
                        }
                        _ => r.removed.push(*s),
                    }
                }
            },
            k if opts.drops(k) => r.removed.push(*s),
            k => {
                if k == Kind::Mpf {
                    let (a, b) = payload_range(d, s);
                    mpf_kept.push((a + 4, out.len() + (a + 4 - s.offset), b - (a + 4)));
                }
                if k == Kind::Trailer {
                    trailer_in_out = Some((s.offset, out.len()));
                }
                out.extend_from_slice(bytes);
            }
        }
    }
    // The MPF index counts from its own TIFF header to each image after EOI; removed
    // segments between the two would leave it pointing at the wrong bytes.
    if let Some((tin, tout)) = trailer_in_out {
        for (min, mout, mlen) in mpf_kept {
            let be = d.get(min..min + 2) == Some(b"MM");
            for (field, v) in tiff::mpf_offsets(&d[min..min + mlen]) {
                let target = min.saturating_add(v as usize);
                if v == 0 || target < tin {
                    continue;
                }
                let new = (tout + (target - tin) - mout) as u32;
                if new != v {
                    let at = mout + field;
                    out[at..at + 4].copy_from_slice(&if be { new.to_be_bytes() } else { new.to_le_bytes() });
                }
            }
        }
    }
    Ok(r)
}

fn jfif(dpi: u16) -> [u8; 18] {
    let [xh, xl] = dpi.to_be_bytes();
    [0xFF, 0xE0, 0x00, 0x10, b'J', b'F', b'I', b'F', 0, 1, 1, 1, xh, xl, xh, xl, 0, 0]
}

pub(crate) fn set_dpi(d: &[u8], info: &Info, dpi: u16) -> Result<Vec<u8>, Error> {
    let mut out = Vec::with_capacity(d.len() + 18);
    let has_jfif = info.segments.iter().any(|s| s.kind == Kind::Density);
    for s in &info.segments {
        let bytes = &d[s.offset..s.offset + s.len];
        let at = out.len();
        let (a, b) = if matches!(s.kind, Kind::Density | Kind::Exif) { payload_range(d, s) } else { (0, 0) };
        match s.kind {
            Kind::Header => {
                out.extend_from_slice(bytes);
                if !has_jfif {
                    out.extend_from_slice(&jfif(dpi));
                }
            }
            Kind::Density if b - a >= 12 => {
                out.extend_from_slice(bytes);
                let o = at + (a - s.offset);
                out[o + 7] = 1;
                out[o + 8..o + 10].copy_from_slice(&dpi.to_be_bytes());
                out[o + 10..o + 12].copy_from_slice(&dpi.to_be_bytes());
            }
            Kind::Density => out.extend_from_slice(&jfif(dpi)),
            Kind::Exif if b >= a + 6 => {
                out.extend_from_slice(bytes);
                let o = at + (a - s.offset);
                tiff::set_resolution(&mut out[o + 6..o + (b - a)], dpi);
            }
            _ => out.extend_from_slice(bytes),
        }
    }
    Ok(out)
}
