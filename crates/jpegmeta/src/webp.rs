//! WebP: RIFF chunk walk, metadata classification and removal (VP8X flags and RIFF size rewritten).
use crate::tiff;
use crate::{Error, ExifMode, Format, Id, Info, Kind, StripOptions, Stripped, Warning, push, xmp_has_gps};
use alloc::vec::Vec;

const FLAG_ICC: u8 = 0x20;
const FLAG_EXIF: u8 = 0x08;
const FLAG_XMP: u8 = 0x04;
const FLAG_ANIM: u8 = 0x02;

fn le16(d: &[u8], o: usize) -> u32 {
    u16::from_le_bytes([d[o], d[o + 1]]) as u32
}
fn le24(d: &[u8], o: usize) -> u32 {
    d[o] as u32 | (d[o + 1] as u32) << 8 | (d[o + 2] as u32) << 16
}
fn le32(d: &[u8], o: usize) -> u32 {
    u32::from_le_bytes([d[o], d[o + 1], d[o + 2], d[o + 3]])
}

fn classify(ty: &[u8; 4]) -> Kind {
    match ty {
        b"VP8X" => Kind::Header,
        b"VP8 " | b"VP8L" | b"ALPH" | b"ANIM" | b"ANMF" => Kind::Image,
        b"ICCP" => Kind::Icc,
        b"EXIF" => Kind::Exif,
        b"XMP " => Kind::Xmp,
        _ => Kind::Other,
    }
}

fn exif_tiff(data: &[u8]) -> &[u8] {
    data.strip_prefix(b"Exif\0\0").unwrap_or(data)
}

pub(crate) fn inspect(d: &[u8], prefix: bool) -> Result<Info, Error> {
    let n = d.len();
    if n < 12 || &d[0..4] != b"RIFF" || &d[8..12] != b"WEBP" {
        return Err(Error::UnknownFormat);
    }
    let mut info = crate::basic(d, Format::WebP);
    push(&mut info.segments, Kind::Header, Id::Chunk(*b"RIFF"), 0, 12)?;
    let riff_end = 8usize.saturating_add(le32(d, 4) as usize);
    if riff_end < 12 {
        return Err(Error::Corrupt("RIFF size smaller than the WEBP header"));
    }
    let end = if riff_end > n {
        info.warnings.push(Warning::Truncated);
        n
    } else {
        riff_end
    };
    let mut p = 12;
    let mut canvas = None;
    let mut bitstream = None;
    let mut exif_read = false;
    while p < end {
        if p + 8 > end {
            if prefix {
                let ty = d.get(p..p + 4).map_or([0; 4], |t| [t[0], t[1], t[2], t[3]]);
                push(&mut info.segments, classify(&ty), Id::Chunk(ty), p, end - p)?;
                if !info.warnings.contains(&Warning::Truncated) {
                    info.warnings.push(Warning::Truncated);
                }
                break;
            }
            return Err(Error::Truncated("WebP chunk header"));
        }
        let ty = [d[p], d[p + 1], d[p + 2], d[p + 3]];
        let size = le32(d, p + 4) as usize;
        let data_end = p.checked_add(8 + size).ok_or(Error::Corrupt("WebP chunk size"))?;
        if data_end > end {
            if prefix {
                push(&mut info.segments, classify(&ty), Id::Chunk(ty), p, end - p)?;
                if !info.warnings.contains(&Warning::Truncated) {
                    info.warnings.push(Warning::Truncated);
                }
                break;
            }
            return Err(Error::Truncated("WebP chunk"));
        }
        let padded = (data_end + (size & 1)).min(end);
        let data = &d[p + 8..data_end];
        let kind = classify(&ty);
        match &ty {
            b"VP8X" if size >= 10 => {
                info.animated |= data[0] & FLAG_ANIM != 0;
                canvas = Some((1 + le24(data, 4), 1 + le24(data, 7)));
            }
            b"VP8 " if size >= 10 && bitstream.is_none() && data[3..6] == [0x9D, 0x01, 0x2A] => {
                bitstream = Some((le16(data, 6) & 0x3FFF, le16(data, 8) & 0x3FFF));
            }
            b"VP8L" if size >= 5 && bitstream.is_none() && data[0] == 0x2F => {
                let bits = le32(data, 1);
                bitstream = Some(((bits & 0x3FFF) + 1, ((bits >> 14) & 0x3FFF) + 1));
            }
            b"ANIM" => info.animated = true,
            b"EXIF" if exif_read => info.has_gps |= tiff::facts(exif_tiff(data)).is_some_and(|f| f.gps),
            b"EXIF" => {
                exif_read = true;
                match tiff::facts(exif_tiff(data)) {
                    Some(f) => crate::apply_exif(&mut info, f),
                    None => info.warnings.push(Warning::BadExif { offset: p }),
                }
            }
            b"XMP " => info.has_gps |= xmp_has_gps(data),
            _ => {}
        }
        push(&mut info.segments, kind, Id::Chunk(ty), p, padded - p)?;
        p = padded;
    }
    if let Some((w, h)) = canvas.or(bitstream) {
        info.width = w;
        info.height = h;
    }
    if riff_end < n {
        push(&mut info.segments, Kind::Trailer, Id::Trailer, riff_end, n - riff_end)?;
        if !info.has_gps {
            info.has_gps = crate::jpeg::trailer_has_gps(d, riff_end, &[]);
        }
    }
    Ok(info)
}

pub(crate) fn strip(d: &[u8], info: &Info, opts: &StripOptions) -> Result<Stripped, Error> {
    let mut r =
        Stripped { data: Vec::with_capacity(d.len()), removed: Vec::new(), edited: Vec::new(), notices: Vec::new() };
    let out = &mut r.data;
    let mut orientation_written = false;
    let mut vp8x = None;
    let (mut icc, mut exif, mut xmp) = (false, false, false);
    let mut trailer = None;
    for s in &info.segments {
        let bytes = &d[s.offset..s.offset + s.len];
        if s.id == Id::Chunk(*b"VP8X") && s.len >= 9 {
            vp8x = Some((out.len(), *s));
        }
        match s.kind {
            Kind::Trailer => {
                if opts.trailer {
                    r.removed.push(*s);
                } else {
                    trailer = Some(bytes);
                }
            }
            Kind::Exif => match opts.exif {
                ExifMode::Keep => {
                    out.extend_from_slice(bytes);
                    exif = true;
                }
                ExifMode::Remove => r.removed.push(*s),
                ExifMode::RemoveGps => {
                    let size = le32(bytes, 4) as usize;
                    let data = &bytes[8..8 + size];
                    if tiff::facts(exif_tiff(data)).is_none() {
                        r.removed.push(*s);
                        continue;
                    }
                    let at = out.len();
                    out.extend_from_slice(bytes);
                    exif = true;
                    let skip = data.len() - exif_tiff(data).len();
                    if tiff::remove_gps(&mut out[at + 8 + skip..at + 8 + size]) {
                        r.edited.push(*s);
                    }
                }
                ExifMode::OrientationOnly => match info.orientation {
                    Some(o) if o != 1 && !orientation_written => {
                        let size = le32(bytes, 4) as usize;
                        let be = tiff::is_be(exif_tiff(&bytes[8..8 + size]));
                        let t = tiff::orientation_only(be, o);
                        out.extend_from_slice(b"EXIF");
                        out.extend_from_slice(&(t.len() as u32).to_le_bytes());
                        out.extend_from_slice(&t);
                        orientation_written = true;
                        exif = true;
                        r.edited.push(*s);
                    }
                    _ => r.removed.push(*s),
                },
            },
            k if opts.drops(k) => r.removed.push(*s),
            k => {
                icc |= k == Kind::Icc;
                xmp |= k == Kind::Xmp;
                out.extend_from_slice(bytes);
            }
        }
    }
    if let Some((at, s)) = vp8x {
        let old = out[at + 8];
        let mut f = old;
        if !icc {
            f &= !FLAG_ICC;
        }
        if !exif {
            f &= !FLAG_EXIF;
        }
        if !xmp {
            f &= !FLAG_XMP;
        }
        if f != old {
            out[at + 8] = f;
            r.edited.push(s);
        }
    }
    let size = (out.len() - 8) as u32;
    if out[4..8] != size.to_le_bytes() {
        out[4..8].copy_from_slice(&size.to_le_bytes());
        r.edited.push(info.segments[0]);
    }
    if let Some(t) = trailer {
        out.extend_from_slice(t);
    }
    Ok(r)
}
