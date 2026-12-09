//! 사진을 PDF로 (img2pdf): photos and scans into one PDF, without uploading
//! them and, when no size limit is asked for, without re-encoding them.
//!
//! The product around two engines: [`jpegmeta`] reads which way up a photo is
//! and removes its metadata (location, camera, date) without touching the
//! picture bytes, and `pdfpages` (R5-02; [`pdfpages`] is a stand-in written to
//! its contract until it merges) puts JPEG and PNG data into PDF pages as it is.
//!
//! Three operations, shared by the command line and the WebAssembly module of
//! the offline web app:
//!
//! - [`inspect`]: what a dropped file is, which way up, whether it carries a
//!   location, and whether it goes into the PDF as it is or the browser has to
//!   convert it first (WebP, HEIC, transparent PNG, ...);
//! - [`build`]: the PDF, one page per picture, each turned by its EXIF
//!   orientation and the user's quarter turns, metadata removed;
//! - [`png`]: an opaque PNG from canvas pixels, for pictures the browser had
//!   to convert or crop but that should stay sharp (screenshots).
//!
//! Every operation takes bytes and a JSON options object and returns a JSON
//! metadata object and bytes, which is exactly what crosses the WebAssembly
//! boundary (`[u32 LE: JSON length][JSON][bytes]`, see `wasm`).
#![deny(unsafe_code)]

pub mod json;
pub mod pdfpages;
#[cfg(target_arch = "wasm32")]
pub mod wasm;

use std::fmt::Write as _;

use jpegmeta::{ExifMode, Format, Kind, Notice, StripOptions};
use json::{Json, push_str};
use pdfpages::{Fit, Image, ImageOpts, Orient, Paper, Refusal};

/// An operation's result: metadata (a JSON object) and the bytes it produced.
#[derive(Debug)]
pub struct Output {
    /// JSON object text.
    pub meta: String,
    /// The bytes produced (a PDF or a PNG; empty for `inspect` and errors).
    pub data: Vec<u8>,
}

fn error(code: &str, message: &str) -> Output {
    let mut m = String::from("{\"error\":");
    push_str(&mut m, code);
    m.push_str(",\"message\":");
    push_str(&mut m, message);
    m.push('}');
    Output {
        meta: m,
        data: Vec::new(),
    }
}

/// Run operation `op` (`inspect`, `build`, `png`) on `input` with JSON `opts`.
pub fn run(op: &str, input: &[u8], opts: &[u8]) -> Output {
    let o = match std::str::from_utf8(opts)
        .map_err(|e| e.to_string())
        .and_then(json::parse)
    {
        Ok(o) => o,
        Err(e) => return error("options", &e),
    };
    match op {
        "inspect" => Output {
            meta: inspect(input).to_json(),
            data: Vec::new(),
        },
        "build" => match parse_build(&o).and_then(|(opts, items)| build(input, &opts, &items)) {
            Ok(b) => Output {
                meta: b.to_json(),
                data: b.pdf,
            },
            Err(e) => error(e.code, &e.message),
        },
        "png" => {
            let w = o.get("width").and_then(Json::as_usize).unwrap_or(0);
            let h = o.get("height").and_then(Json::as_usize).unwrap_or(0);
            match png(input, w, h) {
                Ok((bytes, gray)) => {
                    let meta = format!(
                        "{{\"bytes\":{},\"color\":\"{}\"}}",
                        bytes.len(),
                        if gray { "gray" } else { "rgb" }
                    );
                    Output { meta, data: bytes }
                }
                Err(e) => error("png", e),
            }
        }
        _ => error("op", "unknown operation"),
    }
}

/// `[u32 LE: JSON length][JSON][bytes]`.
pub fn frame(o: &Output) -> Vec<u8> {
    let mut v = Vec::with_capacity(4 + o.meta.len() + o.data.len());
    v.extend_from_slice(&(o.meta.len() as u32).to_le_bytes());
    v.extend_from_slice(o.meta.as_bytes());
    v.extend_from_slice(&o.data);
    v
}

// ------------------------------------------------------------------ inspect

/// What [`inspect`] found out about one file.
#[derive(Clone, Debug, PartialEq)]
pub struct Inspected {
    /// `jpeg`, `png`, `webp`, `heic`, `avif`, `gif`, `bmp`, `tiff` or `unknown`.
    pub format: &'static str,
    /// Stored size in pixels (0 when not read).
    pub width: u32,
    /// Stored height in pixels.
    pub height: u32,
    /// EXIF orientation (JPEG APP1, PNG eXIf, WebP EXIF), 1 when absent. Browsers
    /// follow it for JPEG and PNG, and so does [`build`].
    pub orientation: u8,
    /// DPI the file says it was saved at.
    pub dpi: Option<(f64, f64)>,
    /// The file says where it was taken.
    pub has_gps: bool,
    /// The file has EXIF (camera, date, ...).
    pub has_exif: bool,
    /// Bytes of metadata [`build`] leaves out.
    pub metadata_bytes: usize,
    /// [`build`] takes it as it is (the PDF holds the same picture bytes).
    pub direct: bool,
    /// Why not, when not: `format`, `damaged`, `alpha`, `interlaced`, `coding`, `components`, `gps`.
    pub reason: Option<&'static str>,
    /// `gray`, `rgb`, `cmyk`, `indexed` when direct.
    pub color: Option<&'static str>,
}

impl Inspected {
    /// One JSON object.
    pub fn to_json(&self) -> String {
        let mut m = String::new();
        let _ = write!(
            m,
            "{{\"format\":\"{}\",\"width\":{},\"height\":{},\"orientation\":{},\"dpi\":",
            self.format, self.width, self.height, self.orientation
        );
        match self.dpi {
            Some((x, y)) => {
                let _ = write!(m, "[{},{}]", jnum(x), jnum(y));
            }
            None => m.push_str("null"),
        }
        let _ = write!(
            m,
            ",\"has_gps\":{},\"has_exif\":{},\"metadata_bytes\":{},\"direct\":{},\"reason\":",
            self.has_gps, self.has_exif, self.metadata_bytes, self.direct
        );
        opt_str(&mut m, self.reason);
        m.push_str(",\"color\":");
        opt_str(&mut m, self.color);
        m.push('}');
        m
    }
}

fn opt_str(m: &mut String, s: Option<&str>) {
    match s {
        Some(s) => push_str(m, s),
        None => m.push_str("null"),
    }
}

fn jnum(v: f64) -> String {
    let r = (v * 1000.0).round() / 1000.0;
    if r.fract() == 0.0 && r.abs() < 1e15 {
        format!("{}", r as i64)
    } else {
        format!("{r}")
    }
}

fn the_strip() -> StripOptions {
    // everything that is not needed to show the picture; the ICC profile stays
    StripOptions {
        exif: ExifMode::Remove,
        ..StripOptions::default()
    }
}

/// Look at one file.
pub fn inspect(d: &[u8]) -> Inspected {
    let mut r = Inspected {
        format: "unknown",
        width: 0,
        height: 0,
        orientation: 1,
        dpi: None,
        has_gps: false,
        has_exif: false,
        metadata_bytes: 0,
        direct: false,
        reason: Some("format"),
        color: None,
    };
    let Some(fmt) = jpegmeta::detect(d) else {
        return r;
    };
    r.format = fmt.name();
    let info = match jpegmeta::inspect(d) {
        Ok(i) => i,
        Err(_) => {
            r.reason = Some(if fmt.editable() { "damaged" } else { "format" });
            return r;
        }
    };
    r.width = info.width;
    r.height = info.height;
    r.has_gps = info.has_gps;
    r.has_exif = info.has(Kind::Exif);
    r.dpi = info.dpi.map(|x| (x.x, x.y));
    r.orientation = info
        .orientation
        .filter(|o| (1..=8).contains(o))
        .unwrap_or(1) as u8;
    if !matches!(fmt, Format::Jpeg | Format::Png) {
        return r;
    }
    match prepare(d, true) {
        Ok(p) => {
            r.direct = true;
            r.reason = None;
            r.color = Some(p.facts.color.name());
            r.width = p.facts.width;
            r.height = p.facts.height;
            r.metadata_bytes = p.removed_bytes;
        }
        Err(e) => r.reason = Some(e),
    }
    r
}

/// A picture ready for the engine.
struct Prepared {
    data: Vec<u8>,
    facts: pdfpages::Facts,
    orientation: u8,
    dpi: Option<(f64, f64)>,
    removed: Vec<&'static str>,
    removed_bytes: usize,
    had_gps: bool,
}

fn refusal(r: Refusal) -> &'static str {
    r.id()
}

/// Strip a JPEG's metadata (the PDF carries the whole file) and check that the
/// engine takes it; a PNG goes as it is (the engine copies only its pixel data).
fn prepare(d: &[u8], use_exif: bool) -> Result<Prepared, &'static str> {
    let info = jpegmeta::inspect(d).map_err(|_| "damaged")?;
    let dpi = info.dpi.map(|x| (x.x, x.y));
    // browsers show JPEG and PNG (eXIf) turned by their EXIF orientation, so the page does too
    let orientation = if use_exif {
        info.orientation
            .filter(|o| (1..=8).contains(o))
            .unwrap_or(1) as u8
    } else {
        1
    };
    match info.format {
        Format::Jpeg => {
            let s = jpegmeta::strip_report(d, &the_strip()).map_err(|_| "damaged")?;
            if s.notices.contains(&Notice::GpsRemains) {
                return Err("gps");
            }
            let facts = pdfpages::probe(&s.data).map_err(refusal)?;
            let mut removed: Vec<&'static str> = Vec::new();
            for seg in &s.removed {
                let k = seg.kind.name();
                if !removed.contains(&k) {
                    removed.push(k);
                }
            }
            Ok(Prepared {
                removed_bytes: d.len() - s.data.len(),
                data: s.data,
                facts,
                orientation,
                dpi,
                removed,
                had_gps: info.has_gps,
            })
        }
        Format::Png => {
            let facts = pdfpages::probe(d).map_err(refusal)?;
            let mut removed: Vec<&'static str> = Vec::new();
            let mut removed_bytes = 0;
            for seg in &info.segments {
                if !matches!(seg.kind, Kind::Header | Kind::Image) {
                    removed_bytes += seg.len;
                    let k = seg.kind.name();
                    if !removed.contains(&k) {
                        removed.push(k);
                    }
                }
            }
            Ok(Prepared {
                data: d.to_vec(),
                facts,
                orientation,
                dpi,
                removed,
                removed_bytes,
                had_gps: info.has_gps,
            })
        }
        _ => Err("format"),
    }
}

// ------------------------------------------------------------------ build

/// One picture of a [`build`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Item {
    /// Its length in the concatenated input.
    pub len: usize,
    /// Quarter turns clockwise, after the EXIF orientation.
    pub turns: u8,
    /// Follow the file's EXIF orientation (a picture the browser already drew upright says false).
    pub exif: bool,
}

/// Layout and limits of a [`build`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BuildOpts {
    /// Paper, margins, fit, orientation.
    pub page: ImageOpts,
}

/// A failed [`build`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BuildError {
    /// `options`, `empty`, or the [`Inspected::reason`] of the picture.
    pub code: &'static str,
    /// For people (and the index of the picture, 1-based, when one is at fault).
    pub message: String,
    /// The picture at fault, 0-based.
    pub index: Option<usize>,
}

fn bad(m: &str) -> BuildError {
    BuildError {
        code: "options",
        message: m.to_string(),
        index: None,
    }
}

/// What one page of a [`build`] holds.
#[derive(Clone, Debug, PartialEq)]
pub struct Page {
    /// `jpeg` or `png`.
    pub format: &'static str,
    /// Stored size in pixels.
    pub width: u32,
    /// Stored height.
    pub height: u32,
    /// Orientation the page shows it in (EXIF and quarter turns together).
    pub orientation: u8,
    /// Kinds of metadata left out (`exif`, `xmp`, `icc` never, ...).
    pub removed: Vec<&'static str>,
    /// Bytes left out.
    pub removed_bytes: usize,
    /// The file said where it was taken; the PDF does not.
    pub gps_removed: bool,
    /// Bytes of the picture inside the PDF.
    pub stream_bytes: usize,
}

/// A finished [`build`].
#[derive(Clone, Debug, PartialEq)]
pub struct Built {
    /// The PDF.
    pub pdf: Vec<u8>,
    /// One entry per page.
    pub pages: Vec<Page>,
}

impl Built {
    /// Metadata JSON (without the PDF).
    pub fn to_json(&self) -> String {
        let mut m = format!("{{\"bytes\":{},\"pages\":[", self.pdf.len());
        for (i, p) in self.pages.iter().enumerate() {
            if i > 0 {
                m.push(',');
            }
            let _ = write!(
                m,
                "{{\"format\":\"{}\",\"width\":{},\"height\":{},\"orientation\":{},\"removed\":[",
                p.format, p.width, p.height, p.orientation
            );
            for (j, k) in p.removed.iter().enumerate() {
                if j > 0 {
                    m.push(',');
                }
                push_str(&mut m, k);
            }
            let _ = write!(
                m,
                "],\"removed_bytes\":{},\"gps_removed\":{},\"stream_bytes\":{}}}",
                p.removed_bytes, p.gps_removed, p.stream_bytes
            );
        }
        m.push_str("]}");
        m
    }
}

/// Read the JSON options of `build`:
/// `{"paper": "a4"|"letter"|"original", "margin_mm": n, "fit": "contain"|"cover",
///   "orient": "auto"|"portrait"|"landscape", "images": [{"len": n, "turns": 0..3, "exif": true}]}`.
pub fn parse_build(o: &Json) -> Result<(BuildOpts, Vec<Item>), BuildError> {
    let paper = match o.get("paper").and_then(Json::as_str).unwrap_or("a4") {
        "a4" => Paper::A4,
        "letter" => Paper::Letter,
        "original" => Paper::Original,
        _ => return Err(bad("paper must be a4, letter or original")),
    };
    let margin_mm = o
        .get("margin_mm")
        .map(|v| v.as_f64().ok_or(()))
        .transpose()
        .map_err(|_| bad("margin_mm"))?;
    let margin_mm = margin_mm.unwrap_or(0.0);
    if !(0.0..=100.0).contains(&margin_mm) {
        return Err(bad("margin_mm must be 0..100"));
    }
    let fit = match o.get("fit").and_then(Json::as_str).unwrap_or("contain") {
        "contain" => Fit::Contain,
        "cover" => Fit::Cover,
        _ => return Err(bad("fit must be contain or cover")),
    };
    let orient = match o.get("orient").and_then(Json::as_str).unwrap_or("auto") {
        "auto" => Orient::Auto,
        "portrait" => Orient::Portrait,
        "landscape" => Orient::Landscape,
        _ => return Err(bad("orient must be auto, portrait or landscape")),
    };
    let list = o
        .get("images")
        .and_then(Json::as_arr)
        .ok_or_else(|| bad("images: a list of {len, turns}"))?;
    let mut items = Vec::with_capacity(list.len());
    for it in list {
        let len = it
            .get("len")
            .and_then(Json::as_usize)
            .ok_or_else(|| bad("images[].len"))?;
        let turns = match it.get("turns") {
            None => 0,
            Some(t) => t
                .as_f64()
                .filter(|t| t.fract() == 0.0)
                .ok_or_else(|| bad("images[].turns"))?
                .rem_euclid(4.0) as u8,
        };
        let exif = it.get("exif").and_then(Json::as_bool).unwrap_or(true);
        items.push(Item { len, turns, exif });
    }
    let page = ImageOpts {
        paper,
        margin: margin_mm * pdfpages::PT_PER_MM,
        fit,
        orient,
    };
    Ok((BuildOpts { page }, items))
}

/// The orientation (EXIF 1..=8) that shows a picture stored with orientation
/// `o` and then turned `turns` quarter turns clockwise.
pub fn turned(o: u8, turns: u8) -> u8 {
    // shown position of stored corner (u, v) under orientation o (see pdfpages::placement)
    fn map(o: u8, (u, v): (i8, i8)) -> (i8, i8) {
        match o {
            2 => (1 - u, v),
            3 => (1 - u, 1 - v),
            4 => (u, 1 - v),
            5 => (1 - v, 1 - u),
            6 => (v, 1 - u),
            7 => (v, u),
            8 => (1 - v, u),
            _ => (u, v),
        }
    }
    let probes = [(0, 0), (1, 0), (0, 1)];
    let want: Vec<(i8, i8)> = probes
        .iter()
        .map(|&p| {
            let mut q = map(o, p);
            for _ in 0..turns % 4 {
                q = map(6, q);
            }
            q
        })
        .collect();
    (1..=8)
        .find(|&c| probes.iter().zip(&want).all(|(&p, &w)| map(c, p) == w))
        .unwrap_or(1)
}

/// Build the PDF from the concatenated files in `input` (`items[i].len` bytes each).
pub fn build(input: &[u8], opts: &BuildOpts, items: &[Item]) -> Result<Built, BuildError> {
    if items.is_empty() {
        return Err(BuildError {
            code: "empty",
            message: "no pictures".into(),
            index: None,
        });
    }
    let total: usize = items
        .iter()
        .try_fold(0usize, |a, i| a.checked_add(i.len))
        .ok_or_else(|| bad("images[].len"))?;
    if total != input.len() {
        return Err(bad(
            "the lengths of the pictures do not add up to the input",
        ));
    }
    let mut prepared = Vec::with_capacity(items.len());
    let mut at = 0;
    for (k, it) in items.iter().enumerate() {
        let d = &input[at..at + it.len];
        at += it.len;
        let p = prepare(d, it.exif).map_err(|code| BuildError {
            code,
            message: format!("picture {}: {}", k + 1, reason_text(code)),
            index: Some(k),
        })?;
        prepared.push(p);
    }
    let images: Vec<Image> = prepared
        .iter()
        .zip(items)
        .map(|(p, it)| Image {
            data: &p.data,
            orientation: turned(p.orientation, it.turns),
            dpi: p.dpi,
        })
        .collect();
    let pdf = pdfpages::images_to_pdf(&images, &opts.page).map_err(|e| BuildError {
        code: e.why.id(),
        message: format!("picture {}: {}", e.index + 1, reason_text(e.why.id())),
        index: Some(e.index),
    })?;
    let pages = prepared
        .iter()
        .zip(&images)
        .map(|(p, im)| Page {
            format: p.facts.format,
            width: p.facts.width,
            height: p.facts.height,
            orientation: im.orientation,
            removed: p.removed.clone(),
            removed_bytes: p.removed_bytes,
            gps_removed: p.had_gps,
            stream_bytes: if p.facts.format == "jpeg" {
                p.data.len()
            } else {
                0
            },
        })
        .collect();
    Ok(Built { pdf, pages })
}

/// English text for a reason id (the app has its own Korean text).
pub fn reason_text(code: &str) -> &'static str {
    match code {
        "format" => {
            "not a JPEG or PNG file (convert it to JPEG first; the web app does this in the browser)"
        }
        "damaged" => "the file is damaged or cut short",
        "alpha" => "a PNG with transparency (the web app puts it on white first)",
        "interlaced" => "an interlaced PNG (the web app converts it first)",
        "coding" => "a JPEG coding PDF readers do not all show (lossless, arithmetic or 12-bit)",
        "components" => "a JPEG with an unusual number of colour channels",
        "gps" => "location data that could not be removed without re-encoding",
        "empty" => "no pictures",
        _ => "not supported",
    }
}

// ------------------------------------------------------------------ png

/// An opaque 8-bit PNG from RGBA pixels (`width * height * 4` bytes): alpha is
/// composited onto white; when every pixel is grey the PNG is greyscale. Each
/// row takes the filter with the smallest sum of absolute differences.
/// Returns the PNG and whether it is greyscale.
pub fn png(rgba: &[u8], width: usize, height: usize) -> Result<(Vec<u8>, bool), &'static str> {
    if width == 0 || height == 0 || width > 1 << 16 || height > 1 << 16 {
        return Err("width and height must be 1..65536");
    }
    if width.checked_mul(height).and_then(|n| n.checked_mul(4)) != Some(rgba.len()) {
        return Err("the pixels are not width * height * 4 bytes");
    }
    let flat = |p: &[u8], c: usize| -> u8 {
        let a = p[3] as u32;
        ((p[c] as u32 * a + 255 * (255 - a) + 127) / 255) as u8
    };
    let gray = rgba.chunks_exact(4).all(|p| p[0] == p[1] && p[1] == p[2]);
    let ch = if gray { 1 } else { 3 };
    let stride = width * ch;
    let mut raw = vec![0u8; stride * height];
    for (i, p) in rgba.chunks_exact(4).enumerate() {
        for c in 0..ch {
            raw[i * ch + c] = flat(p, c);
        }
    }
    let mut filtered = Vec::with_capacity((stride + 1) * height);
    let zero = vec![0u8; stride];
    let mut cand = vec![0u8; stride];
    let mut best = vec![0u8; stride];
    for y in 0..height {
        let row = &raw[y * stride..(y + 1) * stride];
        let up = if y == 0 {
            &zero[..]
        } else {
            &raw[(y - 1) * stride..y * stride]
        };
        let mut best_f = 0u8;
        let mut best_cost = u64::MAX;
        for f in 0..5u8 {
            for x in 0..stride {
                let a = if x >= ch { row[x - ch] } else { 0 };
                let b = up[x];
                let c = if x >= ch { up[x - ch] } else { 0 };
                let pred = match f {
                    0 => 0,
                    1 => a,
                    2 => b,
                    3 => ((a as u16 + b as u16) / 2) as u8,
                    _ => paeth(a, b, c),
                };
                cand[x] = row[x].wrapping_sub(pred);
            }
            let cost: u64 = cand.iter().map(|&v| (v as i8).unsigned_abs() as u64).sum();
            if cost < best_cost {
                best_cost = cost;
                best_f = f;
                best.copy_from_slice(&cand);
            }
        }
        filtered.push(best_f);
        filtered.extend_from_slice(&best);
    }
    let mut z = vec![0x78, 0x9C];
    z.extend_from_slice(&zipkit::deflate::deflate(&filtered, 6));
    z.extend_from_slice(&adler32(&filtered).to_be_bytes());
    let mut out = b"\x89PNG\r\n\x1a\n".to_vec();
    let mut ihdr = Vec::with_capacity(13);
    ihdr.extend_from_slice(&(width as u32).to_be_bytes());
    ihdr.extend_from_slice(&(height as u32).to_be_bytes());
    ihdr.extend_from_slice(&[8, if gray { 0 } else { 2 }, 0, 0, 0]);
    chunk(&mut out, b"IHDR", &ihdr);
    for part in z.chunks(1 << 20) {
        chunk(&mut out, b"IDAT", part);
    }
    chunk(&mut out, b"IEND", &[]);
    Ok((out, gray))
}

fn paeth(a: u8, b: u8, c: u8) -> u8 {
    let p = a as i16 + b as i16 - c as i16;
    let (pa, pb, pc) = (
        (p - a as i16).abs(),
        (p - b as i16).abs(),
        (p - c as i16).abs(),
    );
    if pa <= pb && pa <= pc {
        a
    } else if pb <= pc {
        b
    } else {
        c
    }
}

fn chunk(out: &mut Vec<u8>, ty: &[u8; 4], body: &[u8]) {
    out.extend_from_slice(&(body.len() as u32).to_be_bytes());
    let start = out.len();
    out.extend_from_slice(ty);
    out.extend_from_slice(body);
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn turning_composes() {
        for o in 1..=8u8 {
            assert_eq!(turned(o, 0), o);
            assert_eq!(turned(turned(o, 1), 3), o);
            assert_eq!(turned(turned(o, 2), 2), o);
        }
        assert_eq!(turned(1, 1), 6);
        assert_eq!(turned(1, 2), 3);
        assert_eq!(turned(1, 3), 8);
        assert_eq!(turned(6, 1), 3);
        assert_eq!(turned(8, 1), 1);
        assert_eq!(turned(2, 1), 7);
    }

    #[test]
    fn adler() {
        assert_eq!(adler32(b"Wikipedia"), 0x11E6_0398);
        assert_eq!(adler32(&[]), 1);
    }
}
