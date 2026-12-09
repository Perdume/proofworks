//! PNG: chunk walk with CRC-32, metadata classification, removal and pHYs.
use crate::crc32::crc32;
use crate::tiff;
use crate::{
    Dpi, DpiSource, Error, ExifMode, Format, Id, Info, Kind, StripOptions, Stripped, Warning, push, xmp_has_gps,
};
use alloc::vec::Vec;

pub(crate) const SIGNATURE: &[u8] = b"\x89PNG\r\n\x1a\n";
const SIG_ID: [u8; 4] = [0x89, b'P', b'N', b'G'];
const MAX_WARNINGS: usize = 64;

fn be32(d: &[u8], o: usize) -> u32 {
    u32::from_be_bytes([d[o], d[o + 1], d[o + 2], d[o + 3]])
}

fn keyword(data: &[u8]) -> &[u8] {
    let k = data.iter().position(|&b| b == 0).unwrap_or(data.len());
    &data[..k]
}

fn text_kind(k: &[u8]) -> Kind {
    if k == b"XML:com.adobe.xmp" {
        return Kind::Xmp;
    }
    match k.strip_prefix(b"Raw profile type ") {
        Some(b"exif" | b"APP1") => Kind::Exif,
        Some(b"iptc" | b"8bim") => Kind::Iptc,
        Some(b"xmp") => Kind::Xmp,
        Some(b"icc" | b"icm") => Kind::Icc,
        _ => Kind::Comment,
    }
}

fn classify(ty: &[u8; 4], data: &[u8]) -> Kind {
    match ty {
        b"IHDR" | b"PLTE" | b"IDAT" | b"IEND" | b"tRNS" | b"bKGD" | b"hIST" | b"sPLT" | b"acTL" | b"fcTL" | b"fdAT" => {
            Kind::Image
        }
        b"gAMA" | b"cHRM" | b"sRGB" | b"cICP" | b"mDCV" | b"cLLI" | b"sBIT" => Kind::Color,
        b"iCCP" => Kind::Icc,
        b"pHYs" => Kind::Density,
        b"eXIf" => Kind::Exif,
        b"tEXt" | b"zTXt" | b"iTXt" => text_kind(keyword(data)),
        _ if ty[0] & 0x20 == 0 => Kind::Image,
        _ => Kind::Other,
    }
}

/// The TIFF block of an `eXIf` chunk (some writers put the JPEG `Exif\0\0` prefix in front).
fn exif_tiff(data: &[u8]) -> &[u8] {
    data.strip_prefix(b"Exif\0\0").unwrap_or(data)
}

/// The bytes of an ImageMagick "Raw profile type exif" tEXt chunk:
/// `\n<name>\n<spaces><decimal length>\n<hex, wrapped>`.
fn raw_profile(text: &[u8]) -> Option<Vec<u8>> {
    let mut lines = text.split(|&b| b == b'\n');
    if !lines.next()?.is_empty() {
        return None;
    }
    lines.next()?;
    let len_line = lines.next()?;
    let mut len = 0usize;
    let mut digits = 0;
    for &c in len_line {
        match c {
            b' ' if digits == 0 => {}
            b'0'..=b'9' => {
                len = len.checked_mul(10)?.checked_add((c - b'0') as usize)?;
                digits += 1;
            }
            _ => return None,
        }
    }
    let start = text.len() - lines.clone().map(|l| l.len() + 1).sum::<usize>().min(text.len());
    let mut out = Vec::with_capacity(len.min(text.len() / 2));
    let mut hi = None;
    for &c in &text[start..] {
        let v = match c {
            b'0'..=b'9' => c - b'0',
            b'a'..=b'f' => c - b'a' + 10,
            b'A'..=b'F' => c - b'A' + 10,
            _ => continue,
        };
        match hi.take() {
            None => hi = Some(v),
            Some(h) => {
                out.push(h << 4 | v);
                if out.len() == len {
                    break;
                }
            }
        }
    }
    Some(out)
}

/// The TIFF block of a "Raw profile type exif" tEXt chunk's data.
fn text_tiff(data: &[u8]) -> Option<Vec<u8>> {
    let v = raw_profile(&data[keyword(data).len().saturating_add(1).min(data.len())..])?;
    Some(match v.strip_prefix(b"Exif\0\0") {
        Some(t) => Vec::from(t),
        None => v,
    })
}

/// [`text_tiff`] of a whole chunk, when it is an uncompressed tEXt.
fn text_profile_tiff(s: &crate::Seg, bytes: &[u8]) -> Option<Vec<u8>> {
    if s.id != Id::Chunk(*b"tEXt") {
        return None;
    }
    text_tiff(&bytes[8..bytes.len() - 4])
}

pub(crate) fn inspect(d: &[u8], prefix: bool) -> Result<Info, Error> {
    let n = d.len();
    if !d.starts_with(SIGNATURE) {
        return Err(Error::UnknownFormat);
    }
    let mut info = crate::basic(d, Format::Png);
    push(&mut info.segments, Kind::Header, Id::Chunk(SIG_ID), 0, 8)?;
    let mut p = 8;
    let mut iend = false;
    let mut exif_read = false;
    while p < n {
        if p + 12 > n {
            if prefix {
                let ty = d.get(p + 4..p + 8).map_or([0; 4], |t| [t[0], t[1], t[2], t[3]]);
                push(&mut info.segments, classify(&ty, &[]), Id::Chunk(ty), p, n - p)?;
                break;
            }
            return Err(Error::Truncated("PNG chunk header"));
        }
        let len = be32(d, p) as usize;
        if len > 0x7FFF_FFFF {
            return Err(Error::Corrupt("PNG chunk length over 2^31-1"));
        }
        let end = p + 12 + len;
        let ty = [d[p + 4], d[p + 5], d[p + 6], d[p + 7]];
        if end > n {
            if prefix {
                push(&mut info.segments, classify(&ty, &d[p + 8..]), Id::Chunk(ty), p, n - p)?;
                break;
            }
            return Err(Error::Truncated("PNG chunk"));
        }
        let data = &d[p + 8..p + 8 + len];
        if crc32(&d[p + 4..p + 8 + len]) != be32(d, p + 8 + len) && info.warnings.len() < MAX_WARNINGS {
            info.warnings.push(Warning::BadCrc { offset: p });
        }
        let kind = classify(&ty, data);
        match &ty {
            b"IHDR" if p == 8 && len >= 8 => {
                info.width = be32(data, 0);
                info.height = be32(data, 4);
            }
            b"pHYs" if len >= 9 && info.dpi.is_none() && data[8] == 1 => {
                info.dpi = Some(Dpi {
                    x: be32(data, 0) as f64 * 0.0254,
                    y: be32(data, 4) as f64 * 0.0254,
                    source: DpiSource::Phys,
                });
            }
            b"acTL" => info.animated = true,
            _ => {}
        }
        if kind == Kind::Exif && exif_read {
            // a second EXIF block: only its location matters
            let t = if &ty == b"eXIf" {
                Some(Vec::from(exif_tiff(data)))
            } else if &ty == b"tEXt" {
                text_tiff(data)
            } else {
                None
            };
            info.has_gps |= t.and_then(|t| tiff::facts(&t)).is_some_and(|f| f.gps);
        } else if kind == Kind::Exif {
            let tiff_bytes = if &ty == b"eXIf" {
                Some(Vec::from(exif_tiff(data)))
            } else if &ty == b"tEXt" {
                text_tiff(data)
            } else {
                None
            };
            if let Some(t) = tiff_bytes {
                exif_read = true;
                match tiff::facts(&t) {
                    Some(f) => crate::apply_exif(&mut info, f),
                    None => info.warnings.push(Warning::BadExif { offset: p }),
                }
            }
        }
        if kind == Kind::Xmp {
            info.has_gps |= xmp_has_gps(data);
        }
        push(&mut info.segments, kind, Id::Chunk(ty), p, end - p)?;
        p = end;
        if &ty == b"IEND" {
            iend = true;
            break;
        }
    }
    if !iend {
        info.warnings.push(Warning::Truncated);
    } else if p < n {
        push(&mut info.segments, Kind::Trailer, Id::Trailer, p, n - p)?;
        if !info.has_gps {
            info.has_gps = crate::jpeg::trailer_has_gps(d, p, &[]);
        }
    }
    Ok(info)
}

fn chunk(out: &mut Vec<u8>, ty: &[u8; 4], data: &[u8]) {
    out.extend_from_slice(&(data.len() as u32).to_be_bytes());
    let at = out.len();
    out.extend_from_slice(ty);
    out.extend_from_slice(data);
    let c = crc32(&out[at..]);
    out.extend_from_slice(&c.to_be_bytes());
}

/// Recompute the CRC of the chunk that starts at `at` in `out`.
fn fix_crc(out: &mut [u8], at: usize) {
    let len = be32(out, at) as usize;
    let c = crc32(&out[at + 4..at + 8 + len]);
    out[at + 8 + len..at + 12 + len].copy_from_slice(&c.to_be_bytes());
}

pub(crate) fn strip(d: &[u8], info: &Info, opts: &StripOptions) -> Result<Stripped, Error> {
    let mut r =
        Stripped { data: Vec::with_capacity(d.len()), removed: Vec::new(), edited: Vec::new(), notices: Vec::new() };
    let out = &mut r.data;
    let mut orientation_written = false;
    for s in &info.segments {
        let bytes = &d[s.offset..s.offset + s.len];
        let is_exif_chunk = s.id == Id::Chunk(*b"eXIf");
        match s.kind {
            Kind::Exif => match opts.exif {
                ExifMode::Keep => out.extend_from_slice(bytes),
                ExifMode::Remove => r.removed.push(*s),
                // an ImageMagick text profile becomes a real eXIf chunk without the GPS IFD
                // (when the file has no eXIf of its own); compressed profiles are dropped
                ExifMode::RemoveGps if !is_exif_chunk => {
                    let has_exif_chunk = info.segments.iter().any(|x| x.id == Id::Chunk(*b"eXIf"));
                    match text_profile_tiff(s, bytes) {
                        Some(mut t) if !has_exif_chunk && tiff::facts(&t).is_some() => {
                            tiff::remove_gps(&mut t);
                            chunk(out, b"eXIf", &t);
                            r.edited.push(*s);
                        }
                        _ => r.removed.push(*s),
                    }
                }
                ExifMode::RemoveGps => {
                    let data = &bytes[8..s.len - 4];
                    if tiff::facts(exif_tiff(data)).is_none() {
                        r.removed.push(*s);
                        continue;
                    }
                    let at = out.len();
                    out.extend_from_slice(bytes);
                    let skip = data.len() - exif_tiff(data).len();
                    if tiff::remove_gps(&mut out[at + 8 + skip..at + s.len - 4]) {
                        fix_crc(out, at);
                        r.edited.push(*s);
                    }
                }
                ExifMode::OrientationOnly => match info.orientation {
                    Some(o) if o != 1 && !orientation_written => {
                        let be = is_exif_chunk && tiff::is_be(exif_tiff(&bytes[8..s.len - 4]));
                        chunk(out, b"eXIf", &tiff::orientation_only(be, o));
                        orientation_written = true;
                        r.edited.push(*s);
                    }
                    _ => r.removed.push(*s),
                },
            },
            k if opts.drops(k) => r.removed.push(*s),
            _ => out.extend_from_slice(bytes),
        }
    }
    Ok(r)
}

pub(crate) fn set_dpi(d: &[u8], info: &Info, dpi: u16) -> Result<Vec<u8>, Error> {
    let ppm = (dpi as u32 * 10_000 + 127) / 254;
    let mut phys = [0u8; 9];
    phys[0..4].copy_from_slice(&ppm.to_be_bytes());
    phys[4..8].copy_from_slice(&ppm.to_be_bytes());
    phys[8] = 1;
    let mut out = Vec::with_capacity(d.len() + 21);
    let mut written = false;
    for s in &info.segments {
        let bytes = &d[s.offset..s.offset + s.len];
        match s.id {
            Id::Chunk(ty) if &ty == b"pHYs" => {
                if !written {
                    chunk(&mut out, b"pHYs", &phys);
                    written = true;
                }
            }
            Id::Chunk(ty) if (&ty == b"IDAT" || &ty == b"IEND") && !written => {
                chunk(&mut out, b"pHYs", &phys);
                written = true;
                out.extend_from_slice(bytes);
            }
            Id::Chunk(ty) if &ty == b"eXIf" => {
                let at = out.len();
                out.extend_from_slice(bytes);
                let data = &bytes[8..s.len - 4];
                let skip = data.len() - exif_tiff(data).len();
                if tiff::set_resolution(&mut out[at + 8 + skip..at + s.len - 4], dpi) {
                    fix_crc(&mut out, at);
                }
            }
            _ => out.extend_from_slice(bytes),
        }
    }
    if !written {
        // a truncated file with neither IDAT nor IEND
        chunk(&mut out, b"pHYs", &phys);
    }
    Ok(out)
}
