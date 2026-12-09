//! The PDF copy: the masked, watermarked JPEG on a page of the card's real
//! size (pdfpages), optionally locked with a password (AES-256), and the
//! check of that PDF before it is saved.

use crate::photo::Check;
use crate::standin::pdfsec;
use pdfpages::{Doc, Image, ImageOpts, Kind as HookKind, Obj, Paper};

/// Points per millimetre.
const PT_PER_MM: f64 = 72.0 / 25.4;

/// The PDF of one picture: the page is the picture at `width_mm` wide (the
/// card's real width) plus `margin_mm` on each side. The JPEG goes in byte
/// for byte (DCTDecode); pdfpages writes no document information.
pub fn make(jpeg: &[u8], width_mm: f64, margin_mm: f64) -> Result<Vec<u8>, String> {
    let i = jpegmeta::inspect(jpeg).map_err(|e| e.to_string())?;
    if i.width == 0 || !(width_mm.is_finite() && width_mm > 1.0) {
        return Err(String::from("no picture size"));
    }
    let dpi = i.width as f64 / (width_mm / 25.4);
    let img = Image { data: jpeg, orientation: 1, dpi: Some((dpi, dpi)) };
    let opts = ImageOpts { paper: Paper::Original, margin: margin_mm.max(0.0) * PT_PER_MM, ..ImageOpts::default() };
    pdfpages::images_to_pdf(&[img], &opts).map_err(|e| format!("{e:?}"))
}

/// `pdf` locked with `password` (user password; the owner password is a
/// random one nobody knows, so the permissions cannot be lifted by "the
/// owner"). Printing and copying stay allowed for whoever opens it.
/// `rng`: [`pdfsec::RANDOM_BYTES`] + 24 fresh random bytes.
pub fn lock(pdf: &[u8], password: &str, rng: &[u8]) -> Result<Vec<u8>, String> {
    if password.is_empty() {
        return Err(String::from("empty password"));
    }
    if rng.len() < pdfsec::RANDOM_BYTES + 24 {
        return Err(String::from("not enough random bytes"));
    }
    let doc = Doc::open(pdf).map_err(|e| e.to_string())?;
    let owner: String = rng[pdfsec::RANDOM_BYTES..pdfsec::RANDOM_BYTES + 24].iter().map(|b| format!("{b:02x}")).collect();
    // every permission bit the standard defines (3-6, 9-12), reserved bits 1 (ISO 32000-2 Table 22)
    let perms: i32 = -4;
    let (ed, enc) = pdfsec::new_encryption(password, &owner, perms, rng);
    let hook = |n: u32, g: u16, k: HookKind, d: &[u8]| enc.encrypt(n, g, k, d);
    pdfpages::assemble_with(&[doc], &[(0, 0, 0)], Some((&ed, &hook))).map_err(|e| e.to_string())
}

/// Opens `pdf`, with `password` when it is locked.
pub fn open(pdf: &[u8], password: Option<&str>) -> Result<Doc, String> {
    match pdfpages::encryption(pdf).map_err(|e| e.to_string())? {
        None => Doc::open(pdf).map_err(|e| e.to_string()),
        Some(ed) => {
            let pw = password.ok_or_else(|| String::from("locked"))?;
            let key = pdfsec::open_key(&ed, pw).map_err(|e| format!("{e:?}"))?;
            let dec = pdfsec::object_decryptor(&key);
            let hook = |n: u32, g: u16, k: HookKind, d: &[u8]| dec.decrypt(n, g, k, d);
            Doc::open_with(pdf, &hook).map_err(|e| e.to_string())
        }
    }
}

/// The pictures drawn on page 0: (object number, filters, raw bytes as decoded up to the codec).
fn page_images(doc: &Doc) -> Vec<(u32, Vec<Vec<u8>>, Vec<u8>)> {
    let pd = doc.page_dict(0);
    let res = match pd.get(b"Resources").map(|r| doc.resolve(r)) {
        Some(Obj::Dict(d)) => d,
        _ => return Vec::new(),
    };
    let xo = match res.get(b"XObject").map(|r| doc.resolve(r)) {
        Some(Obj::Dict(d)) => d,
        _ => return Vec::new(),
    };
    let mut out = Vec::new();
    for (_, v) in xo.iter() {
        let Some((n, _)) = v.as_ref() else { continue };
        if let Some(Obj::Stream(d)) = doc.get(n) {
            if d.get(b"Subtype").is_some_and(|s| s.is_name(b"Image")) {
                out.push((n, doc.stream_filters(n), doc.stream_decoded(n).unwrap_or_default()));
            }
        }
    }
    out
}

/// The JPEG inside a copy this bundle made (for the browser to decode for
/// the box check).
pub fn embedded_jpeg(pdf: &[u8], password: Option<&str>) -> Result<Vec<u8>, String> {
    let doc = open(pdf, password)?;
    if doc.page_count() == 0 {
        return Err(String::from("no pages"));
    }
    page_images(&doc)
        .into_iter()
        .find(|(_, f, _)| f.last().is_some_and(|x| x == b"DCTDecode"))
        .map(|(_, _, b)| b)
        .ok_or_else(|| String::from("no JPEG on the page"))
}

/// Checks a PDF copy before download: it opens (with the password when one
/// was set; and not without it, nor with a wrong one), one page, no text on
/// it, one picture, which passes [`crate::photo::check_picture`] with
/// `gray` (the browser's decoding of [`embedded_jpeg`]).
pub fn check(pdf: &[u8], password: Option<&str>, gray: &maskcheck::Gray, boxes: &[maskcheck::Rect]) -> Vec<Check> {
    let mut v = Vec::new();
    let locked = pdfpages::encryption(pdf).ok().flatten().is_some();
    if let Some(pw) = password {
        let refused_plain = matches!(Doc::open(pdf), Err(pdfpages::Error::Encrypted));
        let wrong = format!("{pw}x");
        let refused_wrong = open(pdf, Some(&wrong)).is_err() && open(pdf, Some("")).is_err();
        v.push(Check {
            id: "lock",
            ok: locked && refused_plain && refused_wrong,
            detail: format!("locked {locked}, plain open refused {refused_plain}, wrong password refused {refused_wrong}"),
        });
    } else if locked {
        v.push(Check { id: "lock", ok: false, detail: String::from("locked without a password asked") });
    }
    let doc = match open(pdf, password) {
        Ok(d) => {
            v.push(Check { id: "pdf-open", ok: true, detail: String::new() });
            d
        }
        Err(e) => {
            v.push(Check { id: "pdf-open", ok: false, detail: e });
            return v;
        }
    };
    v.push(Check { id: "pdf-pages", ok: doc.page_count() == 1, detail: format!("{}", doc.page_count()) });
    let content = doc.page_contents(0).unwrap_or_default();
    let pages = crate::standin::paintlog::record(&doc);
    let glyphs = pages.first().map_or(0, |p| p.log.ops.iter().filter(|o| matches!(o, maskcheck::Op::Glyph(_))).count());
    let text_ops = content.windows(2).any(|w| w == b"BT");
    v.push(Check { id: "pdf-text", ok: glyphs == 0 && !text_ops, detail: format!("{glyphs} glyphs") });
    let has_info = doc.trailer().get(b"Info").is_some();
    v.push(Check { id: "pdf-info", ok: !has_info, detail: String::new() });
    let imgs = page_images(&doc);
    let jpeg = imgs.iter().filter(|(_, f, _)| f.last().is_some_and(|x| x == b"DCTDecode")).collect::<Vec<_>>();
    v.push(Check { id: "pdf-image", ok: imgs.len() == 1 && jpeg.len() == 1, detail: format!("{} pictures", imgs.len()) });
    if let Some((_, _, j)) = jpeg.first() {
        v.extend(crate::photo::check_picture(j, crate::photo::Out::Jpeg, gray, boxes));
    }
    v
}
