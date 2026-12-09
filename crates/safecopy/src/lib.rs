//! # safecopy
//!
//! 신분증 사본 안전하게: the engine bundle of the Anollim "safe ID copy"
//! page. A photo of an ID card becomes a copy for one recipient: covered
//! with opaque fills, watermarked with its purpose (the page draws both),
//! saved without metadata, optionally as a password PDF, and **checked
//! before download** by maskcheck and jpegmeta. The same checks run on a
//! photo or PDF someone else masked ("검사만").
//!
//! - [`photo`]: what a photo carries besides its picture, how each box was
//!   covered, whether the EXIF thumbnail shows what a cover hides, and the
//!   check of a JPEG or PNG copy.
//! - [`pdfout`]: the PDF copy (pdfpages), the AES-256 lock (lockkit), and its check.
//! - [`pdfcheck`]: a PDF's pages and revisions judged by maskcheck; places,
//!   glyph counts and kinds of data (kpii), never the text.
//! - [`standin`]: pdftext's paint log until that engine is merged.
//!
//! The page talks to the WebAssembly build through [`run`]: one operation
//! name, input bytes, JSON options; the answer is JSON metadata and bytes
//! ([`frame`]). Pixels arrive already decoded by the browser (grey, one
//! byte each); the bundle has no image decoder.
#![deny(unsafe_code)]
#![warn(missing_docs)]

pub mod json;
pub mod pdfcheck;
pub mod pdfout;
pub mod photo;
pub mod standin;
#[cfg(target_arch = "wasm32")]
mod wasm;

use json::{Json, push_str};
use maskcheck::{Gray, GrayBuf, Rect};

/// The answer to one operation: JSON metadata and bytes.
#[derive(Clone, Debug, PartialEq)]
pub struct Output {
    /// JSON object.
    pub meta: String,
    /// Result bytes (a file, a thumbnail, pictures to decode).
    pub data: Vec<u8>,
}

fn error(code: &str, message: &str) -> Output {
    let mut meta = String::from("{\"error\":");
    push_str(&mut meta, code);
    meta.push_str(",\"message\":");
    push_str(&mut meta, message);
    meta.push('}');
    Output { meta, data: Vec::new() }
}

fn meta(meta: String) -> Output {
    Output { meta, data: Vec::new() }
}

fn rects(o: &Json, key: &str) -> Result<Vec<Rect>, String> {
    let Some(a) = o.get(key) else { return Ok(Vec::new()) };
    let a = a.as_arr().ok_or_else(|| format!("{key} must be an array"))?;
    a.iter()
        .map(|r| {
            let v = r.as_arr().filter(|v| v.len() == 4).ok_or_else(|| format!("{key}: [x, y, w, h]"))?;
            let n: Vec<u32> = v.iter().map(|x| x.as_f64().map_or(0, |f| f.max(0.0).min(u32::MAX as f64) as u32)).collect();
            Ok(Rect::new(n[0], n[1], n[2], n[3]))
        })
        .collect()
}

fn usize_of(o: &Json, key: &str) -> usize {
    o.get(key).and_then(Json::as_usize).unwrap_or(0)
}

fn gray<'a>(px: &'a [u8], w: usize, h: usize) -> Result<Gray<'a>, String> {
    Gray::new(w, h, px).ok_or_else(|| format!("{} grey bytes for {w}x{h}", px.len()))
}

fn hex(s: &str) -> Vec<u8> {
    let b = s.as_bytes();
    (0..b.len() / 2).filter_map(|i| std::str::from_utf8(&b[2 * i..2 * i + 2]).ok().and_then(|x| u8::from_str_radix(x, 16).ok())).collect()
}

/// Splits `input` at `opts.<key>` (the first part's length).
fn split<'a>(input: &'a [u8], o: &Json, key: &str) -> Result<(&'a [u8], &'a [u8]), String> {
    let n = usize_of(o, key);
    if n > input.len() {
        return Err(format!("{key} {n} is past the input ({} bytes)", input.len()));
    }
    Ok(input.split_at(n))
}

/// Runs one operation of the page:
///
/// | op | input | options | answer |
/// |---|---|---|---|
/// | `inspect` | a photo file | | [`photo::Facts`]; bytes: the EXIF thumbnail |
/// | `judge` | grey pixels | `w`, `h`, `boxes` (none: find them), `lossless` | the verdict of each box |
/// | `thumbleak` | grey photo, then grey thumbnail | `w`, `h`, `tw`, `th`, `boxes` | boxes the thumbnail still shows |
/// | `pdf` | the JPEG copy | `width_mm`, `margin_mm`, `password`, `rng` (hex, at least [`pdfout::SEED_BYTES`] random bytes) | bytes: the PDF |
/// | `embedded` | a PDF copy | `password` | bytes: its JPEG |
/// | `check` | the copy, then grey pixels of its picture | `file_len`, `kind` (`jpeg`, `png`, `pdf`), `w`, `h`, `boxes`, `password` | the checks; `ok` when all pass |
/// | `pdfneeds` | a PDF to check | | `needs` [{`id`, `len`}]; bytes: those JPEGs |
/// | `pdfcheck` | the PDF, then grey tiles | `pdf_len`, `tiles` [{`id`, `w`, `h`}] | [`pdfcheck::Report`] |
pub fn run(op: &str, input: &[u8], opts: &[u8]) -> Output {
    let o = match std::str::from_utf8(opts).map_err(|e| e.to_string()).and_then(json::parse) {
        Ok(o) => o,
        Err(e) => return error("options", &e),
    };
    match run_inner(op, input, &o) {
        Ok(out) => out,
        Err(e) => error(op, &e),
    }
}

fn run_inner(op: &str, input: &[u8], o: &Json) -> Result<Output, String> {
    let password = o.get("password").and_then(Json::as_str).filter(|p| !p.is_empty());
    match op {
        "inspect" => {
            let f = photo::facts(input)?;
            let data = f.thumbnail.clone().map(|r| input[r].to_vec()).unwrap_or_default();
            Ok(Output { meta: f.to_json(), data })
        }
        "judge" => {
            let g = gray(input, usize_of(o, "w"), usize_of(o, "h"))?;
            let lossless = o.get("lossless").and_then(Json::as_bool).unwrap_or(false);
            Ok(meta(photo::judged_json(&photo::judge(&g, &rects(o, "boxes")?, lossless))))
        }
        "thumbleak" => {
            let (w, h) = (usize_of(o, "w"), usize_of(o, "h"));
            let (a, b) = split(input, &Json::Obj(vec![(String::from("n"), Json::Num((w * h) as f64))]), "n")?;
            let main = gray(a, w, h)?;
            let thumb = gray(b, usize_of(o, "tw"), usize_of(o, "th"))?;
            let leaks = photo::thumb_leak(&main, &thumb, &rects(o, "boxes")?);
            let mut s = String::from("{\"leaks\":[");
            for (k, r) in leaks.iter().enumerate() {
                if k > 0 {
                    s.push(',');
                }
                s.push_str(&format!("[{},{},{},{}]", r.x, r.y, r.w, r.h));
            }
            s.push_str("]}");
            Ok(meta(s))
        }
        "pdf" => {
            let width = o.get("width_mm").and_then(Json::as_f64).unwrap_or(85.6);
            let margin = o.get("margin_mm").and_then(Json::as_f64).unwrap_or(5.0);
            let mut pdf = pdfout::make(input, width, margin)?;
            if let Some(pw) = password {
                let rng = hex(o.get("rng").and_then(Json::as_str).unwrap_or(""));
                pdf = pdfout::lock(&pdf, pw, &rng)?;
            }
            Ok(Output { meta: format!("{{\"bytes\":{},\"locked\":{}}}", pdf.len(), password.is_some()), data: pdf })
        }
        "embedded" => {
            let j = pdfout::embedded_jpeg(input, password)?;
            Ok(Output { meta: format!("{{\"bytes\":{}}}", j.len()), data: j })
        }
        "check" => {
            let (file, px) = split(input, o, "file_len")?;
            let g = gray(px, usize_of(o, "w"), usize_of(o, "h"))?;
            let boxes = rects(o, "boxes")?;
            let checks = match o.get("kind").and_then(Json::as_str) {
                Some("jpeg") => photo::check_picture(file, photo::Out::Jpeg, &g, &boxes),
                Some("png") => photo::check_picture(file, photo::Out::Png, &g, &boxes),
                Some("pdf") => pdfout::check(file, password, &g, &boxes),
                _ => return Err(String::from("kind must be jpeg, png or pdf")),
            };
            Ok(meta(photo::checks_json(&checks)))
        }
        "pdfneeds" => {
            let needs = pdfcheck::needs(input)?;
            let mut s = String::from("{\"needs\":[");
            let mut data = Vec::new();
            for (k, n) in needs.iter().enumerate() {
                if k > 0 {
                    s.push(',');
                }
                s.push_str(&format!("{{\"id\":{},\"len\":{}}}", n.id, n.jpeg.len()));
                data.extend_from_slice(&n.jpeg);
            }
            s.push_str("]}");
            Ok(Output { meta: s, data })
        }
        "pdfcheck" => {
            let (pdf, mut rest) = split(input, o, "pdf_len")?;
            let mut tiles = Vec::new();
            for t in o.get("tiles").and_then(Json::as_arr).unwrap_or(&[]) {
                let (id, w, h) = (usize_of(t, "id") as u32, usize_of(t, "w"), usize_of(t, "h"));
                let n = w.checked_mul(h).filter(|&n| n <= rest.len()).ok_or("tile past the input")?;
                tiles.push(pdfcheck::Tile { id, img: GrayBuf { w, h, px: rest[..n].to_vec() } });
                rest = &rest[n..];
            }
            Ok(meta(pdfcheck::inspect(pdf, &tiles)?.to_json()))
        }
        _ => Err(format!("unknown operation {op}")),
    }
}

/// `[u32 LE: JSON length][JSON][bytes]`, the buffer the WebAssembly glue reads.
pub fn frame(o: &Output) -> Vec<u8> {
    let mut v = Vec::with_capacity(4 + o.meta.len() + o.data.len());
    v.extend_from_slice(&(o.meta.len() as u32).to_le_bytes());
    v.extend_from_slice(o.meta.as_bytes());
    v.extend_from_slice(&o.data);
    v
}
