//! The PDF copy: the masked, watermarked JPEG on a page of the card's real
//! size (pdfpages), optionally locked with a password (AES-256, lockkit), and the
//! check of that PDF before it is saved.

use crate::photo::Check;
use lockkit::mac::Rng;
use lockkit::pdf::{self as lk, EncryptDict as LkDict, Permissions, Value};
use pdfpages::{Dict, Doc, Image, ImageOpts, Kind as HookKind, Obj, Paper};

/// Points per millimetre.
const PT_PER_MM: f64 = 72.0 / 25.4;

/// Fresh random bytes [`lock`] takes: the seed of lockkit's generator
/// (HMAC_DRBG, at least `lockkit::mac::MIN_SEED` = 32 bytes), from which come
/// the file key, salts, IVs, the document ID and the owner password.
pub const SEED_BYTES: usize = 64;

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

/// pdfpages object to lockkit value (the `/Encrypt` dictionary only).
fn to_value(o: &Obj) -> Value {
    match o {
        Obj::Null => Value::Null,
        Obj::Bool(b) => Value::Bool(*b),
        Obj::Int(i) => Value::Int(*i),
        Obj::Real(r) => Value::Real(*r),
        Obj::Name(n) => Value::Name(n.clone()),
        Obj::Str(s) => Value::Str(s.clone()),
        Obj::Array(a) => Value::Array(a.iter().map(to_value).collect()),
        Obj::Dict(d) | Obj::Stream(d) => Value::Dict(d.iter().map(|(k, v)| (k.to_vec(), to_value(v))).collect()),
        Obj::Ref(n, g) => Value::Ref(*n, *g),
    }
}

/// lockkit value to pdfpages object.
fn to_obj(v: &Value) -> Obj {
    match v {
        Value::Null => Obj::Null,
        Value::Bool(b) => Obj::Bool(*b),
        Value::Int(i) => Obj::Int(*i),
        Value::Real(r) => Obj::Real(*r),
        Value::Name(n) => Obj::Name(n.clone()),
        Value::Str(s) => Obj::Str(s.clone()),
        Value::Array(a) => Obj::Array(a.iter().map(to_obj).collect()),
        Value::Dict(d) => {
            let mut x = Dict::new();
            for (k, v) in d {
                x.insert(k, to_obj(v));
            }
            Obj::Dict(x)
        }
        Value::Ref(n, g) => Obj::Ref(*n, *g),
    }
}

fn kind(k: HookKind) -> lk::Kind {
    match k {
        HookKind::String => lk::Kind::String,
        HookKind::Stream => lk::Kind::Stream,
    }
}

/// `pdf` locked with `password` (user password; the owner password is a
/// random one nobody knows, so the permissions cannot be lifted by "the
/// owner"). Printing and copying stay allowed for whoever opens it.
/// AES-256 (revision 6) by lockkit. `seed`: at least [`SEED_BYTES`] fresh
/// random bytes; the same seed gives the same file.
pub fn lock(pdf: &[u8], password: &str, seed: &[u8]) -> Result<Vec<u8>, String> {
    if password.is_empty() {
        return Err(String::from("empty password"));
    }
    if seed.len() < SEED_BYTES {
        return Err(String::from("not enough random bytes"));
    }
    let mut rng = Rng::new(seed).ok_or_else(|| String::from("not enough random bytes"))?;
    let doc = Doc::open(pdf).map_err(|e| e.to_string())?;
    let mut ob = [0u8; 24];
    rng.fill(&mut ob);
    let owner: String = ob.iter().map(|b| format!("{b:02x}")).collect();
    // every permission bit the standard defines (3-6, 9-12): /P -4
    let ne = lk::new_encryption(password, &owner, Permissions::ALL, &mut rng).map_err(|e| e.code().to_string())?;
    let dict = match to_obj(&ne.dict.to_value()) {
        Obj::Dict(d) => d,
        _ => return Err(String::from("encryption dictionary")),
    };
    let ed = pdfpages::EncryptDict { dict, id: ne.id.to_vec() };
    let enc = ne.encryptor.hook();
    let hook = |n: u32, g: u16, k: HookKind, d: &[u8]| enc(n, g, kind(k), d);
    pdfpages::assemble_with(&[doc], &[(0, 0, 0)], Some((&ed, &hook))).map_err(|e| e.to_string())
}

/// Opens `pdf`, with `password` when it is locked (lockkit: PDF standard
/// security revisions 2 to 6). Errors are lockkit's codes:
/// `wrong-password`, `unsupported`, `malformed`, `integrity`. Read only: a
/// copy is never rewritten without its protection here.
pub fn open(pdf: &[u8], password: Option<&str>) -> Result<Doc, String> {
    match pdfpages::encryption(pdf).map_err(|e| e.to_string())? {
        None => Doc::open(pdf).map_err(|e| e.to_string()),
        Some(ed) => {
            let pw = password.ok_or_else(|| String::from("locked"))?;
            let d = LkDict::from_value(&to_value(&Obj::Dict(ed.dict))).map_err(|e| e.code().to_string())?;
            let id0 = ed.id.first().map_or(&[][..], Vec::as_slice);
            let fk = lk::open_key(&d, id0, pw).map_err(|e| e.code().to_string())?;
            let dec = lk::object_decryptor(&fk);
            let hook = |n: u32, g: u16, k: HookKind, b: &[u8]| dec(n, g, kind(k), b);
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
