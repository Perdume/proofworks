//! Picture bytes: the format (from the first bytes) and the size in pixels.

/// A picture format Word and Hangul both show.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Format {
    Png,
    Jpeg,
    Gif,
    Bmp,
}

impl Format {
    /// File extension.
    pub fn ext(self) -> &'static str {
        match self {
            Format::Png => "png",
            Format::Jpeg => "jpeg",
            Format::Gif => "gif",
            Format::Bmp => "bmp",
        }
    }

    /// MIME type (the package content type).
    pub fn mime(self) -> &'static str {
        match self {
            Format::Png => "image/png",
            Format::Jpeg => "image/jpeg",
            Format::Gif => "image/gif",
            Format::Bmp => "image/bmp",
        }
    }

    /// Extension and media type as Hangul writes them in `content.hpf`.
    pub fn hwpx(self) -> (&'static str, &'static str) {
        match self {
            Format::Png => ("png", "image/png"),
            Format::Jpeg => ("jpg", "image/jpg"),
            Format::Gif => ("gif", "image/gif"),
            Format::Bmp => ("bmp", "image/bmp"),
        }
    }
}

/// Recognizes a picture and reads its size (width, height) in pixels when
/// the header holds it.
pub fn sniff(b: &[u8]) -> Option<(Format, Option<(u32, u32)>)> {
    if b.starts_with(b"\x89PNG\r\n\x1a\n") {
        let dims =
            if b.len() >= 24 && &b[12..16] == b"IHDR" { Some((be32(&b[16..20]), be32(&b[20..24]))) } else { None };
        return Some((Format::Png, dims.filter(|&(w, h)| w > 0 && h > 0)));
    }
    if b.starts_with(&[0xFF, 0xD8, 0xFF]) {
        return Some((Format::Jpeg, jpeg_dims(b)));
    }
    if b.starts_with(b"GIF87a") || b.starts_with(b"GIF89a") {
        let dims = if b.len() >= 10 {
            Some((u16::from_le_bytes([b[6], b[7]]) as u32, u16::from_le_bytes([b[8], b[9]]) as u32))
        } else {
            None
        };
        return Some((Format::Gif, dims.filter(|&(w, h)| w > 0 && h > 0)));
    }
    if b.starts_with(b"BM") && b.len() >= 26 {
        let w = i32::from_le_bytes([b[18], b[19], b[20], b[21]]).unsigned_abs();
        let h = i32::from_le_bytes([b[22], b[23], b[24], b[25]]).unsigned_abs();
        return Some((Format::Bmp, if w > 0 && h > 0 { Some((w, h)) } else { None }));
    }
    None
}

fn be32(b: &[u8]) -> u32 {
    u32::from_be_bytes([b[0], b[1], b[2], b[3]])
}

fn jpeg_dims(b: &[u8]) -> Option<(u32, u32)> {
    let mut i = 2usize;
    let mut steps = 0;
    while i + 4 <= b.len() && steps < 10_000 {
        steps += 1;
        if b[i] != 0xFF {
            i += 1;
            continue;
        }
        let m = b[i + 1];
        if m == 0xFF {
            i += 1;
            continue;
        }
        if m == 0xD8 || m == 0x01 || (0xD0..=0xD7).contains(&m) {
            i += 2;
            continue;
        }
        if m == 0xD9 || m == 0xDA {
            return None;
        }
        let len = u16::from_be_bytes([b[i + 2], b[i + 3]]) as usize;
        if len < 2 {
            return None;
        }
        let sof = matches!(m, 0xC0..=0xCF) && !matches!(m, 0xC4 | 0xC8 | 0xCC);
        if sof && i + 9 <= b.len() {
            let h = u16::from_be_bytes([b[i + 5], b[i + 6]]) as u32;
            let w = u16::from_be_bytes([b[i + 7], b[i + 8]]) as u32;
            return if w > 0 && h > 0 { Some((w, h)) } else { None };
        }
        i += 2 + len;
    }
    None
}

/// The part of a `w`×`h` picture that fills a frame of aspect `fw`:`fh`
/// without stretching, centred: (left, top, right, bottom) cut off, as
/// fractions in 1/100,000 (DrawingML `a:srcRect` units).
pub fn cover_crop(w: u32, h: u32, fw: u64, fh: u64) -> (u32, u32, u32, u32) {
    if w == 0 || h == 0 || fw == 0 || fh == 0 {
        return (0, 0, 0, 0);
    }
    let (w, h) = (w as u64, h as u64);
    // picture wider than frame: w/h > fw/fh  <=>  w*fh > fw*h
    if w * fh > fw * h {
        let keep = h * fw * 100_000 / (fh * w); // fraction of width kept
        let cut = (100_000 - keep.min(100_000)) / 2;
        (cut as u32, 0, cut as u32, 0)
    } else if w * fh < fw * h {
        let keep = w * fh * 100_000 / (fw * h);
        let cut = (100_000 - keep.min(100_000)) / 2;
        (0, cut as u32, 0, cut as u32)
    } else {
        (0, 0, 0, 0)
    }
}
