//! PNG writer (RGBA 8-bit, adaptive filters, DEFLATE from zipkit, `pHYs` from
//! jpegmeta) and a reader for the CLI and the tests (every colour type and bit
//! depth of PNG 1.2, not interlaced).
use crate::Image;

const SIG: &[u8; 8] = b"\x89PNG\r\n\x1a\n";

fn chunk(out: &mut Vec<u8>, ty: &[u8; 4], data: &[u8]) {
    out.extend_from_slice(&(data.len() as u32).to_be_bytes());
    let start = out.len();
    out.extend_from_slice(ty);
    out.extend_from_slice(data);
    let crc = zipkit::crc32::crc32(&out[start..]);
    out.extend_from_slice(&crc.to_be_bytes());
}

fn adler32(d: &[u8]) -> u32 {
    let (mut a, mut b) = (1u32, 0u32);
    for block in d.chunks(5552) {
        for &x in block {
            a += x as u32;
            b += a;
        }
        a %= 65521;
        b %= 65521;
    }
    (b << 16) | a
}

fn paeth(a: u8, b: u8, c: u8) -> u8 {
    let p = a as i16 + b as i16 - c as i16;
    let (pa, pb, pc) = ((p - a as i16).abs(), (p - b as i16).abs(), (p - c as i16).abs());
    if pa <= pb && pa <= pc {
        a
    } else if pb <= pc {
        b
    } else {
        c
    }
}

/// Encode an RGBA picture; with `dpi`, jpegmeta adds the `pHYs` chunk.
/// Deterministic: the same picture gives the same bytes on every platform.
pub fn encode(img: &Image, dpi: Option<u16>) -> Vec<u8> {
    let (w, h) = (img.width as usize, img.height as usize);
    let stride = w * 4;
    let mut raw = Vec::with_capacity((stride + 1) * h);
    let zero = vec![0u8; stride];
    let mut cand = vec![0u8; stride];
    let mut best = vec![0u8; stride];
    for y in 0..h {
        let cur = &img.rgba[y * stride..(y + 1) * stride];
        let prev = if y == 0 { &zero[..] } else { &img.rgba[(y - 1) * stride..y * stride] };
        let mut best_ty = 0u8;
        let mut best_cost = u64::MAX;
        for ty in 0..5u8 {
            for i in 0..stride {
                let a = if i >= 4 { cur[i - 4] } else { 0 };
                let b = prev[i];
                let c = if i >= 4 { prev[i - 4] } else { 0 };
                cand[i] = cur[i].wrapping_sub(match ty {
                    0 => 0,
                    1 => a,
                    2 => b,
                    3 => ((a as u16 + b as u16) / 2) as u8,
                    _ => paeth(a, b, c),
                });
            }
            // minimum sum of absolute differences (the libpng heuristic)
            let cost: u64 = cand.iter().map(|&v| (v as i8).unsigned_abs() as u64).sum();
            if cost < best_cost {
                best_cost = cost;
                best_ty = ty;
                best.copy_from_slice(&cand);
            }
        }
        raw.push(best_ty);
        raw.extend_from_slice(&best);
    }
    let mut z = vec![0x78, 0x9c];
    z.extend_from_slice(&zipkit::deflate::deflate(&raw, 6));
    z.extend_from_slice(&adler32(&raw).to_be_bytes());

    let mut out = SIG.to_vec();
    let mut ihdr = Vec::with_capacity(13);
    ihdr.extend_from_slice(&img.width.to_be_bytes());
    ihdr.extend_from_slice(&img.height.to_be_bytes());
    ihdr.extend_from_slice(&[8, 6, 0, 0, 0]);
    chunk(&mut out, b"IHDR", &ihdr);
    chunk(&mut out, b"IDAT", &z);
    chunk(&mut out, b"IEND", &[]);
    match dpi {
        // set_dpi only fails on a PNG it cannot read; this one it can
        Some(d) => jpegmeta::set_dpi(&out, d).unwrap_or(out),
        None => out,
    }
}

/// Why a PNG could not be read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DecodeError {
    /// Not a PNG, or a chunk is cut short.
    NotPng,
    /// IHDR values this reader does not handle.
    Unsupported(&'static str),
    /// The compressed data is damaged.
    Corrupt,
    /// Over the pixel limit.
    TooLarge,
}

/// The `pHYs` resolution in dots per inch, if it is in metres.
pub fn dpi(png: &[u8]) -> Option<f64> {
    let i = jpegmeta::inspect(png).ok()?;
    i.dpi.map(|d| d.x)
}

/// Decode to RGBA 8-bit (16-bit samples keep their high byte; palette and
/// `tRNS` applied; grey expanded).
pub fn decode(d: &[u8]) -> Result<Image, DecodeError> {
    if d.len() < 8 || &d[..8] != SIG {
        return Err(DecodeError::NotPng);
    }
    let mut pos = 8;
    let (mut w, mut h, mut depth, mut ct) = (0u32, 0u32, 0u8, 0u8);
    let mut plte: &[u8] = &[];
    let mut trns: &[u8] = &[];
    let mut idat = Vec::new();
    let mut seen_ihdr = false;
    while pos + 8 <= d.len() {
        let len = u32::from_be_bytes([d[pos], d[pos + 1], d[pos + 2], d[pos + 3]]) as usize;
        let ty = &d[pos + 4..pos + 8];
        let body = d.get(pos + 8..pos + 8 + len).ok_or(DecodeError::NotPng)?;
        let crc = d.get(pos + 8 + len..pos + 12 + len).ok_or(DecodeError::NotPng)?;
        if zipkit::crc32::crc32(&d[pos + 4..pos + 8 + len]).to_be_bytes() != crc {
            return Err(DecodeError::Corrupt);
        }
        match ty {
            b"IHDR" => {
                if len != 13 {
                    return Err(DecodeError::NotPng);
                }
                w = u32::from_be_bytes([body[0], body[1], body[2], body[3]]);
                h = u32::from_be_bytes([body[4], body[5], body[6], body[7]]);
                depth = body[8];
                ct = body[9];
                if body[12] != 0 {
                    return Err(DecodeError::Unsupported("interlaced PNG"));
                }
                if body[10] != 0 || body[11] != 0 {
                    return Err(DecodeError::Unsupported("compression or filter method"));
                }
                seen_ihdr = true;
            }
            b"PLTE" => plte = body,
            b"tRNS" => trns = body,
            b"IDAT" => idat.extend_from_slice(body),
            b"IEND" => break,
            _ => {}
        }
        pos += 12 + len;
    }
    if !seen_ihdr || w == 0 || h == 0 {
        return Err(DecodeError::NotPng);
    }
    if w as u64 * h as u64 > crate::engine::MAX_PIXELS {
        return Err(DecodeError::TooLarge);
    }
    let channels = match (ct, depth) {
        (0, 1 | 2 | 4 | 8 | 16) => 1,
        (2, 8 | 16) => 3,
        (3, 1 | 2 | 4 | 8) => 1,
        (4, 8 | 16) => 2,
        (6, 8 | 16) => 4,
        _ => return Err(DecodeError::Unsupported("colour type and bit depth")),
    };
    let bits = channels * depth as usize;
    let stride = (w as usize * bits).div_ceil(8);
    let bpp = bits.div_ceil(8).max(1);
    if idat.len() < 2 || idat[0] & 0x0f != 8 || ((idat[0] as u16) << 8 | idat[1] as u16) % 31 != 0 {
        return Err(DecodeError::Corrupt);
    }
    let want = (stride + 1) * h as usize;
    let raw = zipkit::inflate::inflate(&idat[2..], want).map_err(|_| DecodeError::Corrupt)?;
    if raw.len() < want {
        return Err(DecodeError::Corrupt);
    }
    let mut data = vec![0u8; stride * h as usize];
    for y in 0..h as usize {
        let ft = raw[y * (stride + 1)];
        let src = &raw[y * (stride + 1) + 1..(y + 1) * (stride + 1)];
        let (done, rest) = data.split_at_mut(y * stride);
        let prev = if y == 0 { None } else { Some(&done[(y - 1) * stride..]) };
        let cur = &mut rest[..stride];
        for i in 0..stride {
            let a = if i >= bpp { cur[i - bpp] } else { 0 };
            let b = prev.map_or(0, |p| p[i]);
            let c = if i >= bpp { prev.map_or(0, |p| p[i - bpp]) } else { 0 };
            cur[i] = src[i].wrapping_add(match ft {
                0 => 0,
                1 => a,
                2 => b,
                3 => ((a as u16 + b as u16) / 2) as u8,
                4 => paeth(a, b, c),
                _ => return Err(DecodeError::Corrupt),
            });
        }
    }
    let n = w as usize * h as usize;
    let mut out = Vec::with_capacity(n * 4);
    let sample = |row: &[u8], i: usize| -> u16 {
        match depth {
            16 => u16::from_be_bytes([row[i * 2], row[i * 2 + 1]]),
            8 => row[i] as u16,
            _ => {
                let per = 8 / depth as usize;
                let byte = row[i / per];
                let shift = 8 - depth as usize * (i % per + 1);
                ((byte >> shift) & ((1u8 << depth) - 1)) as u16
            }
        }
    };
    let to8 = |v: u16| -> u8 {
        match depth {
            16 => (v >> 8) as u8,
            8 => v as u8,
            _ => (v * 255 / ((1u16 << depth) - 1)) as u8,
        }
    };
    let key = |k: usize| -> Option<u16> { trns.get(k * 2..k * 2 + 2).map(|b| u16::from_be_bytes([b[0], b[1]])) };
    for y in 0..h as usize {
        let row = &data[y * stride..(y + 1) * stride];
        for x in 0..w as usize {
            match ct {
                0 => {
                    let v = sample(row, x);
                    let a = if key(0) == Some(v) { 0 } else { 255 };
                    let g = to8(v);
                    out.extend_from_slice(&[g, g, g, a]);
                }
                2 => {
                    let (r, g, b) = (sample(row, x * 3), sample(row, x * 3 + 1), sample(row, x * 3 + 2));
                    let a = if trns.len() >= 6 && key(0) == Some(r) && key(1) == Some(g) && key(2) == Some(b) {
                        0
                    } else {
                        255
                    };
                    out.extend_from_slice(&[to8(r), to8(g), to8(b), a]);
                }
                3 => {
                    let i = sample(row, x) as usize;
                    let c = plte.get(i * 3..i * 3 + 3).ok_or(DecodeError::Corrupt)?;
                    out.extend_from_slice(&[c[0], c[1], c[2], *trns.get(i).unwrap_or(&255)]);
                }
                4 => {
                    let g = to8(sample(row, x * 2));
                    out.extend_from_slice(&[g, g, g, to8(sample(row, x * 2 + 1))]);
                }
                _ => {
                    for k in 0..4 {
                        out.push(to8(sample(row, x * 4 + k)));
                    }
                }
            }
        }
    }
    Ok(Image { width: w, height: h, rgba: out })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip_with_dpi() {
        let mut v = Vec::new();
        for i in 0..(37 * 23) {
            v.extend_from_slice(&[(i * 7) as u8, (i * 13) as u8, (i / 3) as u8, (i * 31) as u8]);
        }
        let img = Image::new(37, 23, v).unwrap();
        let png = encode(&img, Some(300));
        assert_eq!(decode(&png).unwrap(), img);
        assert_eq!(dpi(&png).map(|d| d.round()), Some(300.0));
        let info = jpegmeta::inspect(&png).unwrap();
        assert_eq!((info.width, info.height), (37, 23));
        assert!(dpi(&encode(&img, None)).is_none());
    }

    #[test]
    fn errors() {
        assert_eq!(decode(b"nope"), Err(DecodeError::NotPng));
        let img = Image::new(2, 2, vec![9; 16]).unwrap();
        let mut png = encode(&img, None);
        let n = png.len();
        png[n - 20] ^= 0xff;
        assert!(decode(&png).is_err());
        for cut in 0..png.len() {
            let _ = decode(&png[..cut]);
        }
    }
}
