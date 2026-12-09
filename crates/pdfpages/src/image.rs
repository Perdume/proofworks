//! Photos to pages (R5-02 brief, "사진 → 쪽"): JPEG files go in as they are
//! (`/DCTDecode`, size and components from the SOF marker, an Adobe CMYK
//! JPEG gets `/Decode [1 0 1 0 1 0 1 0]` because it is stored inverted), PNG
//! files without alpha or interlacing as their IDAT data (`/FlateDecode` with
//! `/Predictor 15`). Nothing is decoded or re-encoded.
//!
//! The layout, the EXIF-style orientation of [`Image`] and [`probe`] follow
//! the contract the photo app (R5-04, `crates/img2pdf`) was built against;
//! the output is byte for byte what its stand-in wrote, so its golden files
//! still hold.

use alloc::string::String;
use alloc::vec::Vec;
use core::fmt::Write as _;

/// `f64::round` (half away from zero) without `std`.
fn round(x: f64) -> f64 {
    if !x.is_finite() || x.abs() >= 4.5e15 {
        return x;
    }
    let a = if x < 0.0 { -x } else { x };
    let t = a as i64 as f64;
    let r = if a - t >= 0.5 { t + 1.0 } else { t };
    if x < 0.0 { -r } else { r }
}

/// PostScript points per millimetre.
pub const PT_PER_MM: f64 = 72.0 / 25.4;
/// The largest page side Acrobat opens without `/UserUnit` (200 inches).
pub const MAX_PAGE_PT: f64 = 14_400.0;

/// Paper size.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Paper {
    /// 210 × 297 mm.
    A4,
    /// 8.5 × 11 inches.
    Letter,
    /// The picture's own size at its DPI (96 when the file does not say), plus margins.
    Original,
    /// Width and height in points (portrait sense; [`Orient`] may swap them).
    Custom(f64, f64),
}

/// How the picture fills the area inside the margins.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fit {
    /// The whole picture, as large as fits, centred.
    Contain,
    /// The whole area, centred; what sticks out is clipped (it stays in the file).
    Cover,
}

/// Page orientation for A4, Letter and custom paper.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Orient {
    /// Landscape when the picture, as shown, is wider than tall.
    Auto,
    /// Always portrait.
    Portrait,
    /// Always landscape.
    Landscape,
}

/// Page layout for [`images_to_pdf`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ImageOpts {
    /// Paper size.
    pub paper: Paper,
    /// Margin on every side, in points.
    pub margin: f64,
    /// Contain or cover.
    pub fit: Fit,
    /// Page orientation.
    pub orient: Orient,
}

impl Default for ImageOpts {
    fn default() -> Self {
        ImageOpts {
            paper: Paper::A4,
            margin: 0.0,
            fit: Fit::Contain,
            orient: Orient::Auto,
        }
    }
}

/// One picture, one page.
#[derive(Clone, Copy, Debug)]
pub struct Image<'a> {
    /// A JPEG or PNG file.
    pub data: &'a [u8],
    /// How the stored pixels are turned to be seen, in EXIF terms: 1 as stored,
    /// 2 mirrored, 3 turned 180°, 4 flipped, 5 transposed, 6 turned 90° clockwise,
    /// 7 transversed, 8 turned 90° counter-clockwise. Anything else counts as 1.
    pub orientation: u8,
    /// Horizontal and vertical DPI the file was saved at, for [`Paper::Original`].
    pub dpi: Option<(f64, f64)>,
}

/// Colour model of a picture as the PDF will declare it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Color {
    /// `/DeviceGray`.
    Gray,
    /// `/DeviceRGB`.
    Rgb,
    /// `/DeviceCMYK` (JPEG only).
    Cmyk,
    /// `/Indexed /DeviceRGB` (PNG palette).
    Indexed,
}

impl Color {
    /// Lower-case name for JSON.
    pub fn name(self) -> &'static str {
        match self {
            Color::Gray => "gray",
            Color::Rgb => "rgb",
            Color::Cmyk => "cmyk",
            Color::Indexed => "indexed",
        }
    }
}

/// What [`probe`] read: the facts the PDF needs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Facts {
    /// `jpeg` or `png`.
    pub format: &'static str,
    /// Stored width in pixels.
    pub width: u32,
    /// Stored height in pixels.
    pub height: u32,
    /// Bits per component.
    pub bpc: u8,
    /// Colour model.
    pub color: Color,
    /// JPEG: an Adobe APP14 marker is present (a 4-component JPEG is then stored inverted).
    pub adobe: bool,
}

/// Why a picture is not taken as it is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refusal {
    /// Neither JPEG nor PNG.
    NotJpegOrPng,
    /// The file ends early or a structure is malformed.
    Damaged,
    /// PNG with an alpha channel or a transparent colour (tRNS).
    Transparency,
    /// Interlaced PNG.
    Interlaced,
    /// A JPEG coding PDF readers do not all decode: lossless, hierarchical,
    /// arithmetic, 12-bit, or a height given only in DNL.
    JpegCoding,
    /// A JPEG with 2 components or more than 4.
    Components,
    /// No pictures were given.
    Empty,
}

impl Refusal {
    /// Short id for JSON: `format`, `damaged`, `alpha`, `interlaced`, `coding`, `components`, `empty`.
    pub fn id(self) -> &'static str {
        match self {
            Refusal::NotJpegOrPng => "format",
            Refusal::Damaged => "damaged",
            Refusal::Transparency => "alpha",
            Refusal::Interlaced => "interlaced",
            Refusal::JpegCoding => "coding",
            Refusal::Components => "components",
            Refusal::Empty => "empty",
        }
    }
}

/// [`images_to_pdf`] refused picture `index` (0-based) for `why`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ImageError {
    /// Which picture.
    pub index: usize,
    /// Why.
    pub why: Refusal,
}

/// Whether [`images_to_pdf`] takes this file as it is, and what it read.
pub fn probe(d: &[u8]) -> Result<Facts, Refusal> {
    if d.len() >= 3 && d[0] == 0xFF && d[1] == 0xD8 && d[2] == 0xFF {
        jpeg(d)
    } else if d.starts_with(b"\x89PNG\r\n\x1a\n") {
        png(d).map(|p| p.facts)
    } else {
        Err(Refusal::NotJpegOrPng)
    }
}

fn be16(d: &[u8], i: usize) -> Option<usize> {
    Some(((*d.get(i)? as usize) << 8) | *d.get(i + 1)? as usize)
}

fn be32(d: &[u8], i: usize) -> Option<u32> {
    let b = d.get(i..i + 4)?;
    Some(u32::from_be_bytes([b[0], b[1], b[2], b[3]]))
}

/// Walk the markers up to the first SOS.
fn jpeg(d: &[u8]) -> Result<Facts, Refusal> {
    let mut i = 2;
    let mut adobe = false;
    let mut sof: Option<Facts> = None;
    loop {
        // fill bytes: any number of 0xFF before the marker code
        if d.get(i) != Some(&0xFF) {
            return Err(Refusal::Damaged);
        }
        while d.get(i) == Some(&0xFF) {
            i += 1;
        }
        let m = *d.get(i).ok_or(Refusal::Damaged)?;
        i += 1;
        match m {
            0x01 | 0xD0..=0xD7 => continue,
            0xD8 | 0xD9 | 0x00 => return Err(Refusal::Damaged),
            _ => {}
        }
        let len = be16(d, i).ok_or(Refusal::Damaged)?;
        if len < 2 || i + len > d.len() {
            return Err(Refusal::Damaged);
        }
        let seg = &d[i + 2..i + len];
        match m {
            0xDA => return sof.map(|f| Facts { adobe, ..f }).ok_or(Refusal::Damaged),
            0xEE if seg.starts_with(b"Adobe") => adobe = true,
            0xC0..=0xCF if !matches!(m, 0xC4 | 0xC8 | 0xCC) => {
                if sof.is_some() {
                    return Err(Refusal::Damaged);
                }
                if !matches!(m, 0xC0..=0xC2) {
                    return Err(Refusal::JpegCoding);
                }
                if seg.len() < 6 {
                    return Err(Refusal::Damaged);
                }
                let (p, h, w, n) = (
                    seg[0],
                    be16(seg, 1).unwrap_or(0),
                    be16(seg, 3).unwrap_or(0),
                    seg[5],
                );
                if p != 8 || h == 0 {
                    return Err(Refusal::JpegCoding);
                }
                if w == 0 || seg.len() < 6 + 3 * n as usize {
                    return Err(Refusal::Damaged);
                }
                let color = match n {
                    1 => Color::Gray,
                    3 => Color::Rgb,
                    4 => Color::Cmyk,
                    _ => return Err(Refusal::Components),
                };
                sof = Some(Facts {
                    format: "jpeg",
                    width: w as u32,
                    height: h as u32,
                    bpc: 8,
                    color,
                    adobe: false,
                });
            }
            _ => {}
        }
        i += len;
    }
}

struct Png {
    facts: Facts,
    channels: u8,
    palette: Vec<u8>,
    idat: Vec<u8>,
}

fn png(d: &[u8]) -> Result<Png, Refusal> {
    let mut i = 8;
    let mut ihdr: Option<(u32, u32, u8, u8)> = None;
    let mut palette = Vec::new();
    let mut idat = Vec::new();
    let mut ended = false;
    while i + 8 <= d.len() {
        let len = be32(d, i).ok_or(Refusal::Damaged)? as usize;
        let ty = &d[i + 4..i + 8];
        let body = d
            .get(i + 8..(i + 8).checked_add(len).ok_or(Refusal::Damaged)?)
            .ok_or(Refusal::Damaged)?;
        if i + 12 + len > d.len() {
            return Err(Refusal::Damaged);
        }
        if ihdr.is_none() && ty != b"IHDR" {
            return Err(Refusal::Damaged);
        }
        match ty {
            b"IHDR" => {
                if ihdr.is_some() || body.len() != 13 {
                    return Err(Refusal::Damaged);
                }
                let (w, h) = (be32(body, 0).unwrap_or(0), be32(body, 4).unwrap_or(0));
                let (bd, ct, comp, filt, lace) = (body[8], body[9], body[10], body[11], body[12]);
                let ok_depth = match ct {
                    0 => matches!(bd, 1 | 2 | 4 | 8 | 16),
                    2 | 4 | 6 => matches!(bd, 8 | 16),
                    3 => matches!(bd, 1 | 2 | 4 | 8),
                    _ => false,
                };
                if w == 0
                    || h == 0
                    || w > 0x7FFF_FFFF
                    || h > 0x7FFF_FFFF
                    || !ok_depth
                    || comp != 0
                    || filt != 0
                    || lace > 1
                {
                    return Err(Refusal::Damaged);
                }
                if matches!(ct, 4 | 6) {
                    return Err(Refusal::Transparency);
                }
                if lace == 1 {
                    return Err(Refusal::Interlaced);
                }
                ihdr = Some((w, h, bd, ct));
            }
            b"PLTE" => {
                if body.is_empty() || body.len() % 3 != 0 || body.len() > 768 {
                    return Err(Refusal::Damaged);
                }
                palette = body.to_vec();
            }
            b"tRNS" => return Err(Refusal::Transparency),
            b"IDAT" => idat.extend_from_slice(body),
            b"IEND" => {
                ended = true;
                break;
            }
            _ => {}
        }
        i += 12 + len;
    }
    let (w, h, bd, ct) = ihdr.ok_or(Refusal::Damaged)?;
    if !ended || idat.is_empty() || (ct == 3 && palette.is_empty()) {
        return Err(Refusal::Damaged);
    }
    let (color, channels) = match ct {
        0 => (Color::Gray, 1),
        2 => (Color::Rgb, 3),
        _ => (Color::Indexed, 1),
    };
    let facts = Facts {
        format: "png",
        width: w,
        height: h,
        bpc: bd,
        color,
        adobe: false,
    };
    Ok(Png {
        facts,
        channels,
        palette,
        idat,
    })
}

/// The affine map (a b c d e f) that draws the unit square of the stored picture
/// into the box (x, y, w, h), turned by `orientation` (EXIF 1..=8).
///
/// PDF puts the stored picture's first row at the top of the unit square:
/// stored (u, v), v = 1 at the top. Each orientation is the map from stored
/// (u, v) to shown (u', v') in that same square:
/// 1 (u, v), 2 (1-u, v), 3 (1-u, 1-v), 4 (u, 1-v),
/// 5 (1-v, 1-u), 6 (v, 1-u), 7 (v, u), 8 (1-v, u);
/// then x + w·u', y + h·v'.
pub fn placement(orientation: u8, x: f64, y: f64, w: f64, h: f64) -> [f64; 6] {
    match orientation {
        2 => [-w, 0.0, 0.0, h, x + w, y],
        3 => [-w, 0.0, 0.0, -h, x + w, y + h],
        4 => [w, 0.0, 0.0, -h, x, y + h],
        5 => [0.0, -h, -w, 0.0, x + w, y + h],
        6 => [0.0, -h, w, 0.0, x, y + h],
        7 => [0.0, h, w, 0.0, x, y],
        8 => [0.0, h, -w, 0.0, x + w, y],
        _ => [w, 0.0, 0.0, h, x, y],
    }
}

/// True for the orientations that swap width and height.
pub fn swaps(orientation: u8) -> bool {
    matches!(orientation, 5..=8)
}

/// A PDF number: at most three decimals, no exponent, no `-0`.
fn num(out: &mut Vec<u8>, v: f64) {
    let r = round(v * 1000.0) / 1000.0;
    let r = if r == 0.0 { 0.0 } else { r };
    let mut s = String::new();
    let _ = write!(s, "{r:.3}");
    let t = s.trim_end_matches('0').trim_end_matches('.');
    out.extend_from_slice(t.as_bytes());
}

/// The page size and where the picture goes, in points: (page w, page h,
/// picture box [x, y, w, h], clip rectangle for a cover layout).
fn layout(f: &Facts, img: &Image, o: &ImageOpts) -> (f64, f64, [f64; 4], Option<[f64; 4]>) {
    let (sw, sh) = (f.width as f64, f.height as f64);
    let (dw, dh) = if swaps(img.orientation) {
        (sh, sw)
    } else {
        (sw, sh)
    };
    let margin = if o.margin.is_finite() && o.margin > 0.0 {
        o.margin
    } else {
        0.0
    };
    if o.paper == Paper::Original {
        let (dx, dy) = match img.dpi {
            Some((x, y)) if x.is_finite() && y.is_finite() && x >= 1.0 && y >= 1.0 => (x, y),
            _ => (96.0, 96.0),
        };
        let (dx, dy) = if swaps(img.orientation) {
            (dy, dx)
        } else {
            (dx, dy)
        };
        let (mut w, mut h) = (dw * 72.0 / dx, dh * 72.0 / dy);
        let big = (w + 2.0 * margin).max(h + 2.0 * margin);
        let m = if big > MAX_PAGE_PT {
            let s = (MAX_PAGE_PT - 2.0 * margin).max(1.0) / w.max(h);
            w *= s;
            h *= s;
            margin.min(MAX_PAGE_PT / 4.0)
        } else {
            margin
        };
        let (w, h) = (w.max(1.0), h.max(1.0));
        return (w + 2.0 * m, h + 2.0 * m, [m, m, w, h], None);
    }
    let (pw, ph) = match o.paper {
        Paper::A4 => (210.0 * PT_PER_MM, 297.0 * PT_PER_MM),
        Paper::Letter => (612.0, 792.0),
        Paper::Custom(w, h) if w.is_finite() && h.is_finite() && w >= 3.0 && h >= 3.0 => {
            (w.min(MAX_PAGE_PT), h.min(MAX_PAGE_PT))
        }
        _ => (210.0 * PT_PER_MM, 297.0 * PT_PER_MM),
    };
    let landscape = match o.orient {
        Orient::Auto => dw > dh,
        Orient::Portrait => false,
        Orient::Landscape => true,
    };
    let (pw, ph) = if landscape == (pw > ph) {
        (pw, ph)
    } else {
        (ph, pw)
    };
    let m = if 2.0 * margin < pw.min(ph) - 2.0 {
        margin
    } else {
        0.0
    };
    let (bw, bh) = (pw - 2.0 * m, ph - 2.0 * m);
    let s = match o.fit {
        Fit::Contain => (bw / dw).min(bh / dh),
        Fit::Cover => (bw / dw).max(bh / dh),
    };
    let (w, h) = (dw * s, dh * s);
    let clip = (o.fit == Fit::Cover).then_some([m, m, bw, bh]);
    (pw, ph, [m + (bw - w) / 2.0, m + (bh - h) / 2.0, w, h], clip)
}

/// One page per picture, in order. JPEG data is copied byte for byte (strip its
/// metadata first: everything in the file goes into the PDF); PNG contributes
/// its palette and IDAT data, nothing else.
pub fn images_to_pdf(images: &[Image], opts: &ImageOpts) -> Result<Vec<u8>, ImageError> {
    if images.is_empty() {
        return Err(ImageError {
            index: 0,
            why: Refusal::Empty,
        });
    }
    let total: usize = images.iter().map(|i| i.data.len()).sum();
    let mut out: Vec<u8> = Vec::with_capacity(total + 600 * images.len() + 400);
    let mut offsets: Vec<usize> = Vec::with_capacity(3 * images.len() + 2);
    out.extend_from_slice(b"%PDF-1.7\n%\xE2\xE3\xCF\xD3\n");
    // 1 catalog, 2 page tree, then image, contents, page for each picture
    let page_obj = |k: usize| 5 + 3 * k;
    offsets.push(out.len());
    out.extend_from_slice(b"1 0 obj\n<< /Type /Catalog /Pages 2 0 R >>\nendobj\n");
    offsets.push(out.len());
    out.extend_from_slice(b"2 0 obj\n<< /Type /Pages /Kids [");
    for k in 0..images.len() {
        if k > 0 {
            out.push(b' ');
        }
        let _ = write_bytes(&mut out, format_args!("{} 0 R", page_obj(k)));
    }
    let _ = write_bytes(
        &mut out,
        format_args!("] /Count {} >>\nendobj\n", images.len()),
    );
    for (k, img) in images.iter().enumerate() {
        let err = |why| ImageError { index: k, why };
        let (facts, stream, filter) = if img.data.first() == Some(&0xFF) {
            let f = jpeg(img.data).map_err(err)?;
            (f, None, String::from("/Filter /DCTDecode"))
        } else if img.data.starts_with(b"\x89PNG\r\n\x1a\n") {
            let p = png(img.data).map_err(err)?;
            let filter = alloc::format!(
                "/Filter /FlateDecode /DecodeParms << /Predictor 15 /Colors {} /BitsPerComponent {} /Columns {} >>",
                p.channels,
                p.facts.bpc,
                p.facts.width
            );
            (p.facts.clone(), Some(p), filter)
        } else {
            return Err(err(Refusal::NotJpegOrPng));
        };
        let n = 3 + 3 * k;
        // image XObject
        offsets.push(out.len());
        let _ = write_bytes(
            &mut out,
            format_args!(
                "{n} 0 obj\n<< /Type /XObject /Subtype /Image /Width {} /Height {} /BitsPerComponent {} /ColorSpace ",
                facts.width, facts.height, facts.bpc
            ),
        );
        match facts.color {
            Color::Gray => out.extend_from_slice(b"/DeviceGray"),
            Color::Rgb => out.extend_from_slice(b"/DeviceRGB"),
            Color::Cmyk => out.extend_from_slice(b"/DeviceCMYK"),
            Color::Indexed => {
                let pal = &stream.as_ref().map(|p| p.palette.as_slice()).unwrap_or(&[]);
                let _ = write_bytes(
                    &mut out,
                    format_args!("[/Indexed /DeviceRGB {} <", pal.len() / 3 - 1),
                );
                for b in pal.iter() {
                    let _ = write_bytes(&mut out, format_args!("{b:02X}"));
                }
                out.extend_from_slice(b">]");
            }
        }
        if facts.color == Color::Cmyk && facts.adobe {
            out.extend_from_slice(b" /Decode [1 0 1 0 1 0 1 0]");
        }
        out.push(b' ');
        out.extend_from_slice(filter.as_bytes());
        let data: &[u8] = match &stream {
            Some(p) => &p.idat,
            None => img.data,
        };
        let _ = write_bytes(
            &mut out,
            format_args!(" /Length {} >>\nstream\n", data.len()),
        );
        out.extend_from_slice(data);
        out.extend_from_slice(b"\nendstream\nendobj\n");
        // contents
        let (pw, ph, b, clip) = layout(&facts, img, opts);
        let m = placement(img.orientation, b[0], b[1], b[2], b[3]);
        let mut c: Vec<u8> = Vec::with_capacity(96);
        c.extend_from_slice(b"q\n");
        if let Some(r) = clip {
            for v in r {
                num(&mut c, v);
                c.push(b' ');
            }
            c.extend_from_slice(b"re W n\n");
        }
        for v in m {
            num(&mut c, v);
            c.push(b' ');
        }
        c.extend_from_slice(b"cm\n/Im1 Do\nQ\n");
        offsets.push(out.len());
        let _ = write_bytes(
            &mut out,
            format_args!("{} 0 obj\n<< /Length {} >>\nstream\n", n + 1, c.len()),
        );
        out.extend_from_slice(&c);
        out.extend_from_slice(b"\nendstream\nendobj\n");
        // page
        offsets.push(out.len());
        let _ = write_bytes(
            &mut out,
            format_args!(
                "{} 0 obj\n<< /Type /Page /Parent 2 0 R /MediaBox [0 0 ",
                n + 2
            ),
        );
        num(&mut out, pw);
        out.push(b' ');
        num(&mut out, ph);
        let _ = write_bytes(
            &mut out,
            format_args!(
                "] /Resources << /XObject << /Im1 {n} 0 R >> >> /Contents {} 0 R >>\nendobj\n",
                n + 1
            ),
        );
    }
    let xref = out.len();
    let _ = write_bytes(
        &mut out,
        format_args!("xref\n0 {}\n0000000000 65535 f \n", offsets.len() + 1),
    );
    for o in &offsets {
        let _ = write_bytes(&mut out, format_args!("{o:010} 00000 n \n"));
    }
    let _ = write_bytes(
        &mut out,
        format_args!(
            "trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n",
            offsets.len() + 1
        ),
    );
    Ok(out)
}

fn write_bytes(out: &mut Vec<u8>, args: core::fmt::Arguments) -> core::fmt::Result {
    let mut s = String::new();
    s.write_fmt(args)?;
    out.extend_from_slice(s.as_bytes());
    Ok(())
}

/// The image XObject entries and stored data for a JPEG or PNG file, as
/// [`images_to_pdf`] would write them: for
/// [`Doc::assemble_with_replacements`](crate::Doc::assemble_with_replacements)
/// when a picture is swapped for a re-encoded one. The entries include
/// `/DecodeParms null` for a JPEG, so the old stream's parameters go.
pub fn image_stream(data: &[u8]) -> Result<(crate::Dict, Vec<u8>), Refusal> {
    use crate::Obj;
    let name = |s: &[u8]| Obj::Name(s.to_vec());
    let mut d = crate::Dict::new();
    d.insert(b"Type", name(b"XObject"));
    d.insert(b"Subtype", name(b"Image"));
    let (facts, palette, bytes) = if data.first() == Some(&0xFF) {
        (jpeg(data)?, Vec::new(), data.to_vec())
    } else if data.starts_with(b"\x89PNG\r\n\x1a\n") {
        let p = png(data)?;
        (p.facts, p.palette, p.idat)
    } else {
        return Err(Refusal::NotJpegOrPng);
    };
    d.insert(b"Width", Obj::Int(facts.width as i64));
    d.insert(b"Height", Obj::Int(facts.height as i64));
    d.insert(b"BitsPerComponent", Obj::Int(facts.bpc as i64));
    let cs = match facts.color {
        Color::Gray => name(b"DeviceGray"),
        Color::Rgb => name(b"DeviceRGB"),
        Color::Cmyk => name(b"DeviceCMYK"),
        Color::Indexed => Obj::Array(alloc::vec![
            name(b"Indexed"),
            name(b"DeviceRGB"),
            Obj::Int((palette.len() / 3) as i64 - 1),
            Obj::Str(palette),
        ]),
    };
    d.insert(b"ColorSpace", cs);
    if facts.format == "jpeg" {
        d.insert(b"Filter", name(b"DCTDecode"));
        d.insert(b"DecodeParms", Obj::Null);
        if facts.color == Color::Cmyk && facts.adobe {
            d.insert(
                b"Decode",
                Obj::Array(
                    [1, 0, 1, 0, 1, 0, 1, 0]
                        .iter()
                        .map(|&v| Obj::Int(v))
                        .collect(),
                ),
            );
        } else {
            d.insert(b"Decode", Obj::Null);
        }
    } else {
        let channels = match facts.color {
            Color::Rgb => 3,
            _ => 1,
        };
        let mut p = crate::Dict::new();
        p.insert(b"Predictor", Obj::Int(15));
        p.insert(b"Colors", Obj::Int(channels));
        p.insert(b"BitsPerComponent", Obj::Int(facts.bpc as i64));
        p.insert(b"Columns", Obj::Int(facts.width as i64));
        d.insert(b"Filter", name(b"FlateDecode"));
        d.insert(b"DecodeParms", Obj::Dict(p));
        d.insert(b"Decode", Obj::Null);
    }
    Ok((d, bytes))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tiny_jpeg(n: u8, adobe: bool) -> Vec<u8> {
        let mut v = alloc::vec![0xFF, 0xD8];
        if adobe {
            v.extend_from_slice(&[
                0xFF, 0xEE, 0, 14, b'A', b'd', b'o', b'b', b'e', 0, 100, 0, 0, 0, 0, 0,
            ]);
        }
        let mut sof = alloc::vec![0xFF, 0xC0, 0, 8 + 3 * n, 8, 0, 3, 0, 5, n];
        for c in 0..n {
            sof.extend_from_slice(&[c + 1, 0x11, 0]);
        }
        v.extend_from_slice(&sof);
        v.extend_from_slice(&[0xFF, 0xDA, 0, 2, 0x12, 0x34, 0xFF, 0xD9]);
        v
    }

    #[test]
    fn jpeg_facts() {
        let f = probe(&tiny_jpeg(3, false)).unwrap();
        assert_eq!(
            (f.width, f.height, f.color, f.adobe),
            (5, 3, Color::Rgb, false)
        );
        assert_eq!(probe(&tiny_jpeg(4, true)).unwrap().color, Color::Cmyk);
        assert!(probe(&tiny_jpeg(4, true)).unwrap().adobe);
        assert_eq!(probe(&tiny_jpeg(2, false)), Err(Refusal::Components));
        let mut arith = tiny_jpeg(3, false);
        arith[3] = 0xC9; // SOF9: arithmetic coding
        assert_eq!(probe(&arith), Err(Refusal::JpegCoding));
        for cut in 0..tiny_jpeg(3, false).len() - 4 {
            assert!(probe(&tiny_jpeg(3, false)[..cut]).is_err(), "cut {cut}");
        }
    }

    #[test]
    fn placement_maps_corners() {
        // the stored top-left pixel (u, v) = (0, 1) lands where each orientation shows it
        let at = |o: u8, u: f64, v: f64| {
            let m = placement(o, 0.0, 0.0, 1.0, 1.0);
            (m[0] * u + m[2] * v + m[4], m[1] * u + m[3] * v + m[5])
        };
        // shown corners: (0,1) top-left, (1,1) top-right, (1,0) bottom-right, (0,0) bottom-left
        assert_eq!(at(1, 0.0, 1.0), (0.0, 1.0));
        assert_eq!(at(2, 0.0, 1.0), (1.0, 1.0));
        assert_eq!(at(3, 0.0, 1.0), (1.0, 0.0));
        assert_eq!(at(4, 0.0, 1.0), (0.0, 0.0));
        assert_eq!(at(5, 0.0, 1.0), (0.0, 1.0));
        assert_eq!(at(6, 0.0, 1.0), (1.0, 1.0));
        assert_eq!(at(7, 0.0, 1.0), (1.0, 0.0));
        assert_eq!(at(8, 0.0, 1.0), (0.0, 0.0));
        // and the stored top-right pixel (1, 1)
        assert_eq!(at(5, 1.0, 1.0), (0.0, 0.0));
        assert_eq!(at(6, 1.0, 1.0), (1.0, 0.0));
        assert_eq!(at(7, 1.0, 1.0), (1.0, 1.0));
        assert_eq!(at(8, 1.0, 1.0), (0.0, 1.0));
    }

    #[test]
    fn numbers() {
        let mut v = Vec::new();
        for x in [0.0, -0.0, -0.0001, 1.5, 595.2755905, 12.0, -3.25] {
            num(&mut v, x);
            v.push(b' ');
        }
        assert_eq!(String::from_utf8(v).unwrap(), "0 0 0 1.5 595.276 12 -3.25 ");
    }

    #[test]
    fn layout_a4_auto() {
        let f = Facts {
            format: "jpeg",
            width: 400,
            height: 300,
            bpc: 8,
            color: Color::Rgb,
            adobe: false,
        };
        let img = Image {
            data: &[],
            orientation: 1,
            dpi: None,
        };
        let (pw, ph, b, _) = layout(&f, &img, &ImageOpts::default());
        assert!(pw > ph, "landscape picture, landscape page");
        assert!((b[2] / b[3] - 4.0 / 3.0).abs() < 1e-9);
        let img6 = Image {
            orientation: 6,
            ..img
        };
        let (pw, ph, b, _) = layout(&f, &img6, &ImageOpts::default());
        assert!(pw < ph, "turned picture, portrait page");
        assert!((b[3] / b[2] - 4.0 / 3.0).abs() < 1e-9);
        let o = ImageOpts {
            paper: Paper::Original,
            margin: 0.0,
            ..ImageOpts::default()
        };
        let img300 = Image {
            dpi: Some((300.0, 300.0)),
            ..img
        };
        let (pw, ph, _, _) = layout(&f, &img300, &o);
        assert_eq!((pw, ph), (96.0, 72.0));
    }
}
