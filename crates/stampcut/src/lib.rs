//! # stampcut — 도장·서명 배경 제거
//!
//! Turn a scan or a phone photo of a seal or a signature into a transparent PNG
//! of a set physical size: the ink is kept, the paper becomes transparent, the
//! result is cut to the ink, sized in millimetres at a DPI, and the DPI is
//! written in the PNG (`pHYs`) so word processors place it at that size.
//!
//! Product bundle of this workspace: the ink extraction engine (`inkmask`,
//! R3-10; a stand-in with its API until it merges, see [`engine`]), `jpegmeta`
//! (what a dropped file is, its scan DPI; the `pHYs` chunk of the output) and
//! `zipkit` (DEFLATE for the PNG, inflate for the CLI's PNG input, the ZIP of a
//! batch). The PNG is written here, not by a browser canvas: a canvas stores
//! premultiplied colour, so semi-transparent edge pixels lose their colour and
//! the bytes differ between browsers; written here, the page's download and
//! the CLI's file are the same bytes.
//!
//! Pipeline ([`cut`]): crop (source pixels) → extract the ink → cut to the ink
//! → rotate (any angle, bilinear on premultiplied colour) → cut to the ink
//! again → resize the long side to `mm × dpi / 25.4` pixels (area average down,
//! bilinear up) → PNG with `pHYs`.
#![deny(unsafe_code)]
#![warn(missing_docs)]

#[path = "inkmask_fake.rs"]
pub mod engine;
pub mod json;
pub mod png;
#[cfg(target_arch = "wasm32")]
mod wasm;

use json::Json;

/// A straight-alpha RGBA picture.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Image {
    /// Width in pixels.
    pub width: u32,
    /// Height in pixels.
    pub height: u32,
    /// `width * height * 4` bytes, R G B A.
    pub rgba: Vec<u8>,
}

/// A rectangle in pixels: x, y, width, height.
pub type Rect = (u32, u32, u32, u32);

/// Everything [`cut`] does besides the engine's own settings.
#[derive(Clone, Debug, PartialEq)]
pub struct CutOptions {
    /// Ink extraction settings.
    pub engine: engine::Options,
    /// Work on this part of the source only.
    pub crop: Option<Rect>,
    /// Clockwise rotation in degrees.
    pub rotate: f64,
    /// Cut the result to the ink (otherwise the whole frame is kept).
    pub trim: bool,
    /// Long side of the result in millimetres (needs `dpi`); `None`: pixel size unchanged.
    pub size_mm: Option<f64>,
    /// Resolution written into the PNG (and the scale for `size_mm`).
    pub dpi: Option<u16>,
}

impl Default for CutOptions {
    fn default() -> Self {
        CutOptions { engine: engine::Options::default(), crop: None, rotate: 0.0, trim: true, size_mm: None, dpi: None }
    }
}

/// What [`cut`] made, and what it found on the way.
#[derive(Clone, Debug, PartialEq)]
pub struct Cut {
    /// The result.
    pub image: Image,
    /// Ink colour kept.
    pub ink: [u8; 3],
    /// Paper colour removed.
    pub paper: [u8; 3],
    /// Cut used.
    pub threshold: u8,
    /// Otsu's cut for this picture.
    pub auto_threshold: u8,
    /// Ink pixels found (alpha >= 128, before resizing).
    pub ink_pixels: u64,
    /// Ink box in the (cropped) source, before rotation.
    pub source_bbox: Option<Rect>,
    /// Size of the ink before resizing (after rotation), in pixels.
    pub ink_size: (u32, u32),
}

/// Why nothing came out.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Error {
    /// The pixel buffer does not match the stated size, or a side is zero.
    BadSize,
    /// The picture is over [`engine::MAX_PIXELS`] pixels.
    TooLarge,
    /// The crop rectangle is empty or outside the picture.
    BadCrop,
    /// `size_mm` without `dpi`, or a size or DPI out of range.
    BadTarget(&'static str),
    /// No ink was found (everything became transparent).
    NoInk,
    /// The output would be over [`MAX_OUTPUT_SIDE`] pixels on a side.
    OutputTooLarge,
}

impl Error {
    /// Short machine name.
    pub fn code(&self) -> &'static str {
        match self {
            Error::BadSize => "bad_size",
            Error::TooLarge => "too_large",
            Error::BadCrop => "bad_crop",
            Error::BadTarget(_) => "bad_target",
            Error::NoInk => "no_ink",
            Error::OutputTooLarge => "output_too_large",
        }
    }
    /// What happened, in English.
    pub fn message(&self) -> String {
        match self {
            Error::BadSize => "the pixel buffer does not match width x height x 4".into(),
            Error::TooLarge => format!("the picture is over {} pixels", engine::MAX_PIXELS),
            Error::BadCrop => "the crop rectangle is empty or outside the picture".into(),
            Error::BadTarget(m) => (*m).into(),
            Error::NoInk => "no ink was found".into(),
            Error::OutputTooLarge => format!("the result would be over {MAX_OUTPUT_SIDE} pixels on a side"),
        }
    }
}

impl From<engine::Error> for Error {
    fn from(e: engine::Error) -> Self {
        match e {
            engine::Error::BadSize => Error::BadSize,
            engine::Error::TooLarge => Error::TooLarge,
        }
    }
}

/// Largest output side (10,000 px is 846 mm at 300 DPI).
pub const MAX_OUTPUT_SIDE: u32 = 10_000;

/// Pixels for `mm` millimetres at `dpi`: `round(mm × dpi / 25.4)`, at least 1.
pub fn mm_to_px(mm: f64, dpi: u16) -> u32 {
    ((mm * dpi as f64 / 25.4).round() as u32).max(1)
}

/// Millimetres that `px` pixels print at `dpi`.
pub fn px_to_mm(px: u32, dpi: f64) -> f64 {
    px as f64 * 25.4 / dpi
}

/// Output size for an ink box of `w × h` pixels whose long side becomes `long` pixels.
pub fn scaled(w: u32, h: u32, long: u32) -> (u32, u32) {
    if w >= h {
        (long, ((h as u64 * long as u64 * 2 + w as u64) / (2 * w as u64)).max(1) as u32)
    } else {
        (((w as u64 * long as u64 * 2 + h as u64) / (2 * h as u64)).max(1) as u32, long)
    }
}

impl Image {
    /// Check the buffer length.
    pub fn new(width: u32, height: u32, rgba: Vec<u8>) -> Result<Image, Error> {
        if width == 0 || height == 0 || rgba.len() as u64 != width as u64 * height as u64 * 4 {
            return Err(Error::BadSize);
        }
        Ok(Image { width, height, rgba })
    }

    /// The part inside `r` (which must lie inside the picture).
    pub fn crop(&self, r: Rect) -> Image {
        let (x, y, w, h) = r;
        let mut v = Vec::with_capacity(w as usize * h as usize * 4);
        for row in y..y + h {
            let s = (row as usize * self.width as usize + x as usize) * 4;
            v.extend_from_slice(&self.rgba[s..s + w as usize * 4]);
        }
        Image { width: w, height: h, rgba: v }
    }

    /// Smallest box around the pixels with alpha > 0.
    pub fn alpha_box(&self) -> Option<Rect> {
        let (w, h) = (self.width as usize, self.height as usize);
        let (mut x0, mut y0, mut x1, mut y1) = (usize::MAX, usize::MAX, 0, 0);
        for y in 0..h {
            let row = &self.rgba[y * w * 4..(y + 1) * w * 4];
            let first = (0..w).find(|&x| row[x * 4 + 3] != 0);
            if let Some(f) = first {
                let last = (0..w).rev().find(|&x| row[x * 4 + 3] != 0).unwrap_or(f);
                x0 = x0.min(f);
                x1 = x1.max(last);
                y0 = y0.min(y);
                y1 = y;
            }
        }
        (x0 != usize::MAX).then(|| (x0 as u32, y0 as u32, (x1 - x0 + 1) as u32, (y1 - y0 + 1) as u32))
    }

    /// Rotate clockwise by `deg` degrees; the canvas grows to hold every corner,
    /// new area is transparent. Multiples of 90° are exact.
    pub fn rotate(&self, deg: f64) -> Image {
        let q = deg.rem_euclid(360.0);
        let (w, h) = (self.width as usize, self.height as usize);
        let px = |x: usize, y: usize| &self.rgba[(y * w + x) * 4..(y * w + x) * 4 + 4];
        let right = |k: u32| -> Option<Image> {
            let (nw, nh) = if k % 2 == 1 { (h, w) } else { (w, h) };
            let mut v = Vec::with_capacity(w * h * 4);
            for y in 0..nh {
                for x in 0..nw {
                    let (sx, sy) = match k {
                        1 => (y, h - 1 - x),
                        2 => (w - 1 - x, h - 1 - y),
                        3 => (w - 1 - y, x),
                        _ => (x, y),
                    };
                    v.extend_from_slice(px(sx, sy));
                }
            }
            Some(Image { width: nw as u32, height: nh as u32, rgba: v })
        };
        for k in 0..4u32 {
            if (q - 90.0 * k as f64).abs() < 1e-9 {
                return right(k).unwrap_or_else(|| self.clone());
            }
        }
        if (q - 360.0).abs() < 1e-9 {
            return self.clone();
        }
        let r = q.to_radians();
        let (s, c) = (r.sin() as f32, r.cos() as f32);
        let (wf, hf) = (w as f32, h as f32);
        let nw = ((wf * c.abs() + hf * s.abs()) - 1e-3).ceil().max(1.0) as usize;
        let nh = ((wf * s.abs() + hf * c.abs()) - 1e-3).ceil().max(1.0) as usize;
        let pre = premultiply(&self.rgba);
        let (cx, cy, ncx, ncy) = (wf / 2.0, hf / 2.0, nw as f32 / 2.0, nh as f32 / 2.0);
        let mut out = vec![0u16; nw * nh * 4];
        for y in 0..nh {
            for x in 0..nw {
                // output pixel centre, turned back into the source
                let (dx, dy) = (x as f32 + 0.5 - ncx, y as f32 + 0.5 - ncy);
                let sx = c * dx + s * dy + cx - 0.5;
                let sy = -s * dx + c * dy + cy - 0.5;
                let (fx, fy) = (sx.floor(), sy.floor());
                let (tx, ty) = (sx - fx, sy - fy);
                let mut acc = [0f32; 4];
                for (oy, wy) in [(0i32, 1.0 - ty), (1, ty)] {
                    for (ox, wx) in [(0i32, 1.0 - tx), (1, tx)] {
                        let (xx, yy) = (fx as i32 + ox, fy as i32 + oy);
                        if xx < 0 || yy < 0 || xx >= w as i32 || yy >= h as i32 {
                            continue;
                        }
                        let i = (yy as usize * w + xx as usize) * 4;
                        let k = wx * wy;
                        for ch in 0..4 {
                            acc[ch] += k * pre[i + ch] as f32;
                        }
                    }
                }
                let o = (y * nw + x) * 4;
                for ch in 0..4 {
                    out[o + ch] = (acc[ch] + 0.5).min(65025.0) as u16;
                }
            }
        }
        Image { width: nw as u32, height: nh as u32, rgba: unpremultiply(&out) }
    }

    /// Resample to `nw × nh`: area average when shrinking, bilinear when
    /// enlarging, on premultiplied colour (no dark or light fringes).
    pub fn resize(&self, nw: u32, nh: u32) -> Image {
        if nw == self.width && nh == self.height {
            return self.clone();
        }
        let pre = premultiply(&self.rgba);
        let (w, h) = (self.width as usize, self.height as usize);
        let (nw, nh) = (nw as usize, nh as usize);
        let wx = weights(w, nw);
        let wy = weights(h, nh);
        // horizontal pass: h rows of nw
        let mut mid = vec![0f32; h * nw * 4];
        for y in 0..h {
            for (x, (start, ws)) in wx.iter().enumerate() {
                let mut acc = [0f32; 4];
                for (k, wgt) in ws.iter().enumerate() {
                    let i = (y * w + start + k) * 4;
                    for ch in 0..4 {
                        acc[ch] += wgt * pre[i + ch] as f32;
                    }
                }
                mid[(y * nw + x) * 4..(y * nw + x) * 4 + 4].copy_from_slice(&acc);
            }
        }
        let mut out = vec![0u16; nw * nh * 4];
        for (y, (start, ws)) in wy.iter().enumerate() {
            for x in 0..nw {
                let mut acc = [0f32; 4];
                for (k, wgt) in ws.iter().enumerate() {
                    let i = ((start + k) * nw + x) * 4;
                    for ch in 0..4 {
                        acc[ch] += wgt * mid[i + ch];
                    }
                }
                for ch in 0..4 {
                    out[(y * nw + x) * 4 + ch] = (acc[ch] + 0.5).clamp(0.0, 65025.0) as u16;
                }
            }
        }
        Image { width: nw as u32, height: nh as u32, rgba: unpremultiply(&out) }
    }
}

/// Per output position: first source index and the weights (summing to 1).
fn weights(n: usize, m: usize) -> Vec<(usize, Vec<f32>)> {
    let scale = n as f64 / m as f64;
    (0..m)
        .map(|i| {
            if m <= n {
                // area: the source interval [i*scale, (i+1)*scale)
                let (a, b) = (i as f64 * scale, (i + 1) as f64 * scale);
                let s = a.floor() as usize;
                let e = (b.ceil() as usize).min(n);
                let ws: Vec<f64> = (s..e).map(|j| (b.min(j as f64 + 1.0) - a.max(j as f64)).max(0.0)).collect();
                let t: f64 = ws.iter().sum();
                (s, ws.iter().map(|v| (v / t) as f32).collect())
            } else {
                // bilinear between source pixel centres
                let c = ((i as f64 + 0.5) * scale - 0.5).clamp(0.0, (n - 1) as f64);
                let s = c.floor() as usize;
                let t = c - s as f64;
                if s + 1 < n { (s, vec![(1.0 - t) as f32, t as f32]) } else { (s, vec![1.0]) }
            }
        })
        .collect()
}

/// RGBA → premultiplied `[c·a, c·a, c·a, a·255]` (each 0..=65025).
fn premultiply(rgba: &[u8]) -> Vec<u16> {
    let mut v = Vec::with_capacity(rgba.len());
    for p in rgba.chunks_exact(4) {
        let a = p[3] as u16;
        v.extend_from_slice(&[p[0] as u16 * a, p[1] as u16 * a, p[2] as u16 * a, a * 255]);
    }
    v
}

fn unpremultiply(pre: &[u16]) -> Vec<u8> {
    let mut v = Vec::with_capacity(pre.len());
    for p in pre.chunks_exact(4) {
        let a = ((p[3] as u32 + 127) / 255) as u8;
        if a == 0 {
            v.extend_from_slice(&[0, 0, 0, 0]);
            continue;
        }
        let big = p[3] as u32;
        let c = |x: u16| ((x as u32 * 255 + big / 2) / big).min(255) as u8;
        v.extend_from_slice(&[c(p[0]), c(p[1]), c(p[2]), a]);
    }
    v
}

/// Crop, extract the ink, rotate, cut to the ink, resize ([`CutOptions`]).
pub fn cut(src: &Image, o: &CutOptions) -> Result<Cut, Error> {
    if src.rgba.len() as u64 != src.width as u64 * src.height as u64 * 4 || src.width == 0 || src.height == 0 {
        return Err(Error::BadSize);
    }
    if let (Some(_), None) = (o.size_mm, o.dpi) {
        return Err(Error::BadTarget("a size in millimetres needs a DPI"));
    }
    if let Some(mm) = o.size_mm {
        if !(mm.is_finite() && mm > 0.0 && mm <= 1000.0) {
            return Err(Error::BadTarget("the size must be between 0 and 1000 mm"));
        }
    }
    if o.dpi == Some(0) {
        return Err(Error::BadTarget("the DPI must be at least 1"));
    }
    if !o.rotate.is_finite() {
        return Err(Error::BadTarget("the rotation must be a number"));
    }
    let cropped;
    let base = match o.crop {
        Some((x, y, w, h)) => {
            if w == 0 || h == 0 || x as u64 + w as u64 > src.width as u64 || y as u64 + h as u64 > src.height as u64 {
                return Err(Error::BadCrop);
            }
            cropped = src.crop((x, y, w, h));
            &cropped
        }
        None => src,
    };
    let e = engine::extract(base.width, base.height, &base.rgba, &o.engine)?;
    let mut img = Image { width: e.width, height: e.height, rgba: e.rgba };
    if o.trim {
        let b = e.bbox.ok_or(Error::NoInk)?;
        img = img.crop(b);
    }
    if o.rotate.rem_euclid(360.0) != 0.0 {
        img = img.rotate(o.rotate);
        if o.trim {
            let b = img.alpha_box().ok_or(Error::NoInk)?;
            img = img.crop(b);
        }
    }
    let ink_size = (img.width, img.height);
    if let (Some(mm), Some(dpi)) = (o.size_mm, o.dpi) {
        let long = mm_to_px(mm, dpi);
        if long > MAX_OUTPUT_SIDE {
            return Err(Error::OutputTooLarge);
        }
        let (nw, nh) = scaled(img.width, img.height, long);
        img = img.resize(nw, nh);
    }
    Ok(Cut {
        image: img,
        ink: e.ink,
        paper: e.paper,
        threshold: e.threshold,
        auto_threshold: e.auto_threshold,
        ink_pixels: e.ink_pixels,
        source_bbox: e.bbox,
        ink_size,
    })
}

/// [`cut`], then the PNG (with `pHYs` when a DPI is set).
pub fn export(src: &Image, o: &CutOptions) -> Result<(Cut, Vec<u8>), Error> {
    let c = cut(src, o)?;
    let png = png::encode(&c.image, o.dpi);
    Ok((c, png))
}

// ------------------------------------------------------------------ options

fn hex(c: [u8; 3]) -> String {
    format!("#{:02x}{:02x}{:02x}", c[0], c[1], c[2])
}

/// `#rrggbb` → bytes.
pub fn parse_hex(s: &str) -> Option<[u8; 3]> {
    let s = s.strip_prefix('#')?;
    if s.len() != 6 || !s.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let v = u32::from_str_radix(s, 16).ok()?;
    Some([(v >> 16) as u8, (v >> 8) as u8, v as u8])
}

/// Read [`CutOptions`] from the JSON object the page and the CLI send
/// (see the README for the members).
pub fn parse_options(o: &Json) -> Result<CutOptions, String> {
    let mut c = CutOptions::default();
    let num = |k: &str| o.get(k).filter(|v| **v != Json::Null);
    if let Some(v) = num("ink") {
        let s = v.as_str().ok_or("ink: a string")?;
        c.engine.ink = match s {
            "auto" => engine::Ink::Auto,
            "red" => engine::Ink::Red,
            "blue" => engine::Ink::Blue,
            "black" => engine::Ink::Black,
            _ => engine::Ink::Rgb(parse_hex(s).ok_or("ink: auto, red, blue, black or #rrggbb")?),
        };
    }
    if let Some(v) = num("threshold") {
        c.engine.threshold = Some(v.as_usize().filter(|n| *n <= 255).ok_or("threshold: 0..=255")? as u8);
    }
    if let Some(v) = num("softness") {
        c.engine.softness = v.as_usize().filter(|n| *n <= 100).ok_or("softness: 0..=100")? as u8;
    }
    if let Some(v) = num("flatten") {
        c.engine.flatten = v.as_bool().ok_or("flatten: true or false")?;
    }
    if let Some(v) = num("min_speck") {
        c.engine.min_speck = Some(v.as_usize().filter(|n| *n <= 1 << 24).ok_or("min_speck: a pixel count")? as u32);
    }
    if let Some(v) = num("recolor") {
        c.engine.recolor = Some(parse_hex(v.as_str().unwrap_or("")).ok_or("recolor: #rrggbb")?);
    }
    if let Some(v) = num("crop") {
        let a = v.as_arr().filter(|a| a.len() == 4).ok_or("crop: [x, y, width, height]")?;
        let n: Vec<u32> =
            a.iter().filter_map(|x| x.as_usize()).filter(|x| *x <= u32::MAX as usize).map(|x| x as u32).collect();
        if n.len() != 4 {
            return Err("crop: four whole numbers".into());
        }
        c.crop = Some((n[0], n[1], n[2], n[3]));
    }
    if let Some(v) = num("rotate") {
        c.rotate = v.as_f64().filter(|d| d.is_finite() && d.abs() <= 3600.0).ok_or("rotate: degrees")?;
    }
    if let Some(v) = num("trim") {
        c.trim = v.as_bool().ok_or("trim: true or false")?;
    }
    if let Some(v) = num("size_mm") {
        c.size_mm = Some(v.as_f64().ok_or("size_mm: millimetres")?);
    }
    if let Some(v) = num("dpi") {
        c.dpi = Some(v.as_usize().filter(|n| (1..=65535).contains(n)).ok_or("dpi: 1..=65535")? as u16);
    }
    Ok(c)
}

// ------------------------------------------------------------------ operations

/// An operation's result: JSON metadata and bytes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Output {
    /// JSON object.
    pub meta: String,
    /// Binary result.
    pub data: Vec<u8>,
}

fn error(code: &str, msg: &str) -> Output {
    let mut m = String::from("{\"error\":");
    json::push_str(&mut m, code);
    m.push_str(",\"message\":");
    json::push_str(&mut m, msg);
    m.push('}');
    Output { meta: m, data: Vec::new() }
}

fn source(input: &[u8], o: &Json) -> Result<Image, Output> {
    let w = o.get("width").and_then(Json::as_usize).unwrap_or(0);
    let h = o.get("height").and_then(Json::as_usize).unwrap_or(0);
    if w == 0 || h == 0 || w > u32::MAX as usize || h > u32::MAX as usize {
        return Err(error("bad_size", "width and height of the pixel buffer are required"));
    }
    Image::new(w as u32, h as u32, input.to_vec()).map_err(|e| error(e.code(), &e.message()))
}

fn cut_meta(c: &Cut, o: &CutOptions, extra: &str) -> String {
    let img = &c.image;
    let mut m = format!(
        "{{\"width\":{},\"height\":{},\"ink\":\"{}\",\"paper\":\"{}\",\"threshold\":{},\"auto_threshold\":{},\"ink_pixels\":{},\"ink_width\":{},\"ink_height\":{}",
        img.width,
        img.height,
        hex(c.ink),
        hex(c.paper),
        c.threshold,
        c.auto_threshold,
        c.ink_pixels,
        c.ink_size.0,
        c.ink_size.1
    );
    match c.source_bbox {
        Some((x, y, w, h)) => m.push_str(&format!(",\"bbox\":[{x},{y},{w},{h}]")),
        None => m.push_str(",\"bbox\":null"),
    }
    match o.dpi {
        Some(d) => m.push_str(&format!(
            ",\"dpi\":{d},\"mm_width\":{:.2},\"mm_height\":{:.2}",
            px_to_mm(img.width, d as f64),
            px_to_mm(img.height, d as f64)
        )),
        None => m.push_str(",\"dpi\":null"),
    }
    m.push_str(extra);
    m.push('}');
    m
}

/// What a dropped file is (jpegmeta): `{format, width, height, dpi, orientation, heic}`.
pub fn inspect(file: &[u8]) -> Output {
    match jpegmeta::inspect(file) {
        Ok(i) => {
            let dpi = i.dpi.map(|d| format!("{:.2}", d.x)).unwrap_or_else(|| "null".into());
            let heic = matches!(i.format, jpegmeta::Format::Heic | jpegmeta::Format::Avif);
            Output {
                meta: format!(
                    "{{\"format\":\"{}\",\"width\":{},\"height\":{},\"dpi\":{dpi},\"orientation\":{},\"heic\":{heic}}}",
                    i.format.name(),
                    i.width,
                    i.height,
                    i.orientation.map(|o| o.to_string()).unwrap_or_else(|| "null".into()),
                ),
                data: Vec::new(),
            }
        }
        Err(_) => error("unknown_format", "not a picture this tool reads"),
    }
}

/// Run `op` (`inspect`, `preview`, `export`, `zip`) on `input` with JSON `opts`.
///
/// - `inspect`: a file's bytes → `{format, width, height, dpi, orientation, heic}`.
/// - `preview`: RGBA pixels → the extraction, rotated, *not* cut or resized (RGBA),
///   with `trim_box` (where the cut would be) in the metadata.
/// - `export`: RGBA pixels → the PNG.
/// - `zip`: `[u32 LE name length][name][u32 LE data length][data]...` → a ZIP (stored).
pub fn run(op: &str, input: &[u8], opts: &[u8]) -> Output {
    let o = match std::str::from_utf8(opts).map_err(|e| e.to_string()).and_then(|s| json::parse(s)) {
        Ok(o) => o,
        Err(e) => return error("options", &e),
    };
    match op {
        "inspect" => inspect(input),
        "preview" | "export" => {
            let src = match source(input, &o) {
                Ok(s) => s,
                Err(e) => return e,
            };
            let mut co = match parse_options(&o) {
                Ok(c) => c,
                Err(e) => return error("options", &e),
            };
            if op == "preview" {
                co.trim = false;
                co.size_mm = None;
                match cut(&src, &co) {
                    Ok(c) => {
                        let tb = c.image.alpha_box();
                        let extra = match tb {
                            Some((x, y, w, h)) => format!(",\"trim_box\":[{x},{y},{w},{h}]"),
                            None => ",\"trim_box\":null".into(),
                        };
                        Output { meta: cut_meta(&c, &co, &extra), data: c.image.rgba }
                    }
                    Err(e) => error(e.code(), &e.message()),
                }
            } else {
                match export(&src, &co) {
                    Ok((c, png)) => Output { meta: cut_meta(&c, &co, ""), data: png },
                    Err(e) => error(e.code(), &e.message()),
                }
            }
        }
        "zip" => match unpack(input) {
            Some(files) => {
                let mut w = zipkit::write::Writer::new();
                let fo = zipkit::write::FileOptions { method: zipkit::write::Method::Stored, ..Default::default() };
                for (name, data) in &files {
                    if let Err(e) = w.add_file(name, data, &fo) {
                        return error("zip", &format!("{e:?}"));
                    }
                }
                Output { meta: format!("{{\"files\":{}}}", files.len()), data: w.finish(b"") }
            }
            None => error("zip", "bad file list"),
        },
        _ => error("op", "unknown operation"),
    }
}

fn unpack(mut b: &[u8]) -> Option<Vec<(&[u8], &[u8])>> {
    fn take<'a>(b: &mut &'a [u8]) -> Option<&'a [u8]> {
        let n = u32::from_le_bytes(b.get(..4)?.try_into().ok()?) as usize;
        let s = b.get(4..4usize.checked_add(n)?)?;
        *b = &b[4 + n..];
        Some(s)
    }
    let mut v = Vec::new();
    while !b.is_empty() {
        let name = take(&mut b)?;
        let data = take(&mut b)?;
        v.push((name, data));
    }
    Some(v)
}

/// `[u32 LE: JSON length][JSON][bytes]`.
pub fn frame(o: &Output) -> Vec<u8> {
    let mut v = Vec::with_capacity(4 + o.meta.len() + o.data.len());
    v.extend_from_slice(&(o.meta.len() as u32).to_le_bytes());
    v.extend_from_slice(o.meta.as_bytes());
    v.extend_from_slice(&o.data);
    v
}

#[cfg(test)]
mod tests {
    use super::*;

    fn solid(w: u32, h: u32, f: impl Fn(u32, u32) -> [u8; 4]) -> Image {
        let mut v = Vec::new();
        for y in 0..h {
            for x in 0..w {
                v.extend_from_slice(&f(x, y));
            }
        }
        Image::new(w, h, v).unwrap()
    }

    #[test]
    fn sizes() {
        assert_eq!(mm_to_px(24.0, 300), 283);
        assert_eq!(mm_to_px(18.0, 300), 213);
        assert_eq!(mm_to_px(25.4, 600), 600);
        assert_eq!(scaled(200, 100, 50), (50, 25));
        assert_eq!(scaled(100, 201, 100), (50, 100));
        assert_eq!(scaled(1000, 1, 10), (10, 1));
    }

    #[test]
    fn rotate_right_angles_are_exact() {
        let img = solid(3, 2, |x, y| [x as u8, y as u8, 7, 255]);
        let r = img.rotate(90.0);
        assert_eq!((r.width, r.height), (2, 3));
        // clockwise: the bottom-left corner comes to the top-left
        assert_eq!(&r.rgba[..4], &[0, 1, 7, 255]);
        assert_eq!(r.rotate(270.0), img);
        assert_eq!(img.rotate(180.0).rotate(180.0), img);
        assert_eq!(img.rotate(-90.0), img.rotate(270.0));
    }

    #[test]
    fn rotate_keeps_colour_at_edges() {
        let img =
            solid(
                20,
                20,
                |x, y| if (5..15).contains(&x) && (5..15).contains(&y) { [200, 30, 40, 255] } else { [0, 0, 0, 0] },
            );
        let r = img.rotate(10.0);
        // premultiplied sampling: every visible pixel keeps the ink colour
        for p in r.rgba.chunks_exact(4).filter(|p| p[3] > 8) {
            assert!(p[0] >= 190 && p[1] <= 40 && p[2] <= 50, "{p:?}");
        }
    }

    #[test]
    fn resize_area_average() {
        let img = solid(4, 2, |x, _| if x < 2 { [255, 0, 0, 255] } else { [0, 0, 0, 0] });
        let r = img.resize(2, 1);
        assert_eq!(r.rgba, vec![255, 0, 0, 255, 0, 0, 0, 0]);
        let r = img.resize(1, 1);
        assert_eq!(r.rgba, vec![255, 0, 0, 128]);
        let up = img.resize(8, 4);
        assert_eq!((up.width, up.height), (8, 4));
        assert!(up.rgba.chunks_exact(4).filter(|p| p[3] > 0).all(|p| p[0] == 255 && p[1] == 0));
    }

    #[test]
    fn cut_sizes_and_errors() {
        let img = solid(100, 80, |x, y| {
            let (dx, dy) = (x as f32 - 50.0, y as f32 - 40.0);
            if (dx * dx + dy * dy).sqrt() < 20.0 { [200, 30, 40, 255] } else { [245, 242, 236, 255] }
        });
        let o = CutOptions { size_mm: Some(18.0), dpi: Some(300), ..Default::default() };
        let c = cut(&img, &o).unwrap();
        assert_eq!((c.image.width, c.image.height), (213, 213));
        let o = CutOptions { size_mm: Some(18.0), ..Default::default() };
        assert!(matches!(cut(&img, &o), Err(Error::BadTarget(_))));
        let o = CutOptions { crop: Some((90, 0, 20, 10)), ..Default::default() };
        assert_eq!(cut(&img, &o), Err(Error::BadCrop));
        let blank = solid(30, 30, |_, _| [250, 250, 250, 255]);
        assert_eq!(cut(&blank, &CutOptions::default()), Err(Error::NoInk));
        let o = CutOptions { size_mm: Some(900.0), dpi: Some(600), ..Default::default() };
        assert_eq!(cut(&img, &o), Err(Error::OutputTooLarge));
    }

    #[test]
    fn options_parse() {
        let j = json::parse(r##"{"ink":"#c81e28","threshold":120,"softness":0,"flatten":false,"crop":[1,2,3,4],"rotate":-7.5,"trim":false,"size_mm":24,"dpi":300,"recolor":"#000000","min_speck":0}"##).unwrap();
        let c = parse_options(&j).unwrap();
        assert_eq!(c.engine.ink, engine::Ink::Rgb([0xc8, 0x1e, 0x28]));
        assert_eq!(
            (c.crop, c.rotate, c.trim, c.size_mm, c.dpi),
            (Some((1, 2, 3, 4)), -7.5, false, Some(24.0), Some(300))
        );
        assert_eq!(c.engine.recolor, Some([0, 0, 0]));
        for bad in
            [r#"{"ink":"pink"}"#, r#"{"threshold":256}"#, r#"{"dpi":0}"#, r#"{"crop":[1,2]}"#, r#"{"softness":101}"#]
        {
            assert!(parse_options(&json::parse(bad).unwrap()).is_err(), "{bad}");
        }
    }

    #[test]
    fn zip_op() {
        let mut packed = Vec::new();
        for (n, d) in [("도장.png", &b"abc"[..]), ("b.png", &b""[..])] {
            packed.extend_from_slice(&(n.len() as u32).to_le_bytes());
            packed.extend_from_slice(n.as_bytes());
            packed.extend_from_slice(&(d.len() as u32).to_le_bytes());
            packed.extend_from_slice(d);
        }
        let o = run("zip", &packed, b"{}");
        assert_eq!(o.meta, "{\"files\":2}");
        let a = zipkit::read::Archive::open(&o.data[..]).unwrap();
        assert_eq!(a.entries[0].name, "도장.png".as_bytes());
        assert!(run("zip", &packed[..5], b"{}").meta.contains("error"));
    }
}
