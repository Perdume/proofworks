//! Pictures: the file format from the first bytes, the pixel size from the
//! header, and the printed size.

/// A picture format Hangul shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Format {
    Png,
    Jpeg,
    Gif,
    Bmp,
    Emf,
    Wmf,
}

impl Format {
    /// The format of `data`, from its signature.
    pub fn sniff(data: &[u8]) -> Option<Format> {
        if data.starts_with(b"\x89PNG\r\n\x1a\n") {
            Some(Format::Png)
        } else if data.starts_with(&[0xFF, 0xD8, 0xFF]) {
            Some(Format::Jpeg)
        } else if data.starts_with(b"GIF87a") || data.starts_with(b"GIF89a") {
            Some(Format::Gif)
        } else if data.starts_with(b"BM") && data.len() >= 26 {
            Some(Format::Bmp)
        } else if data.len() >= 44 && data[..4] == [1, 0, 0, 0] && &data[40..44] == b" EMF" {
            Some(Format::Emf)
        } else if data.starts_with(&[0xD7, 0xCD, 0xC6, 0x9A])
            || data.starts_with(&[1, 0, 9, 0])
            || data.starts_with(&[2, 0, 9, 0])
        {
            Some(Format::Wmf)
        } else {
            None
        }
    }

    /// File extension of the `BinData/` part (as Hangul names them).
    pub fn ext(self) -> &'static str {
        match self {
            Format::Png => "png",
            Format::Jpeg => "jpg",
            Format::Gif => "gif",
            Format::Bmp => "bmp",
            Format::Emf => "emf",
            Format::Wmf => "wmf",
        }
    }

    /// Media type of the manifest item in `content.hpf`, as Hangul writes
    /// them (`image/jpg`, not `image/jpeg`).
    pub fn mime(self) -> &'static str {
        match self {
            Format::Png => "image/png",
            Format::Jpeg => "image/jpg",
            Format::Gif => "image/gif",
            Format::Bmp => "image/bmp",
            Format::Emf => "image/x-emf",
            Format::Wmf => "image/x-wmf",
        }
    }
}

fn be16(d: &[u8], i: usize) -> Option<u32> {
    Some(u16::from_be_bytes([*d.get(i)?, *d.get(i + 1)?]) as u32)
}

fn le16(d: &[u8], i: usize) -> Option<u32> {
    Some(u16::from_le_bytes([*d.get(i)?, *d.get(i + 1)?]) as u32)
}

fn le32(d: &[u8], i: usize) -> Option<i32> {
    Some(i32::from_le_bytes([*d.get(i)?, *d.get(i + 1)?, *d.get(i + 2)?, *d.get(i + 3)?]))
}

/// Width and height in pixels, when the header says (PNG, JPEG, GIF, BMP).
pub fn pixels(data: &[u8]) -> Option<(u32, u32)> {
    let (w, h) = match Format::sniff(data)? {
        Format::Png => {
            if data.get(12..16)? != b"IHDR" {
                return None;
            }
            let w = u32::from_be_bytes(data.get(16..20)?.try_into().ok()?);
            let h = u32::from_be_bytes(data.get(20..24)?.try_into().ok()?);
            (w, h)
        }
        Format::Gif => (le16(data, 6)?, le16(data, 8)?),
        Format::Bmp => {
            let w = le32(data, 18)?;
            let h = le32(data, 22)?;
            (w.unsigned_abs(), h.unsigned_abs())
        }
        Format::Jpeg => {
            let mut i = 2;
            loop {
                while data.get(i) == Some(&0xFF) && data.get(i + 1) == Some(&0xFF) {
                    i += 1;
                }
                if *data.get(i)? != 0xFF {
                    return None;
                }
                let m = *data.get(i + 1)?;
                if matches!(m, 0xD8 | 0x01 | 0xD0..=0xD7) {
                    i += 2;
                    continue;
                }
                let len = be16(data, i + 2)? as usize;
                if matches!(m, 0xC0..=0xCF) && !matches!(m, 0xC4 | 0xC8 | 0xCC) {
                    break (be16(data, i + 7)?, be16(data, i + 5)?);
                }
                if len < 2 {
                    return None;
                }
                i += 2 + len;
            }
        }
        Format::Emf | Format::Wmf => return None,
    };
    if w == 0 || h == 0 || w > 1 << 20 || h > 1 << 20 {
        return None;
    }
    Some((w, h))
}

/// Printed size in hundredths of a point: the given size, else the pixel size
/// at 96 dpi (75 per pixel), else 10 × 7.5 cm; scaled down to `max_width`
/// keeping the aspect ratio; at least 1 pt each way.
pub fn printed_size(data: &[u8], width: u32, height: u32, max_width: u32) -> (u32, u32) {
    let (mut w, mut h) = match (width, height) {
        (0, _) | (_, 0) => match pixels(data) {
            Some((pw, ph)) => (pw.saturating_mul(75), ph.saturating_mul(75)),
            None => (28346, 21260),
        },
        wh => wh,
    };
    let max_width = max_width.max(100);
    if w > max_width {
        h = (h as u64 * max_width as u64 / w as u64) as u32;
        w = max_width;
    }
    // at most 22 inches tall
    let max_height = 158400;
    if h > max_height {
        w = (w as u64 * max_height as u64 / h as u64) as u32;
        h = max_height;
    }
    (w.max(100), h.max(100))
}
