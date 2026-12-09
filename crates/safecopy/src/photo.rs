//! Photos: what a file carries besides its picture (jpegmeta), how each
//! covered box was covered (maskcheck), whether the EXIF thumbnail still
//! shows what a cover hides, and the check of a copy before it is saved.

use crate::json::push_str;
use jpegmeta::{Format, Kind};
use maskcheck::{BoxKind, BoxReport, Gray, NoiseFloor, Rect};
use std::fmt::Write as _;
use std::ops::Range;

/// What a photo file says about itself, besides the picture.
#[derive(Clone, Debug, PartialEq)]
pub struct Facts {
    /// `jpeg`, `png`, `webp`, `heic`, `avif`, `gif`, `bmp`, `tiff`.
    pub format: &'static str,
    /// Stored size.
    pub width: u32,
    /// Stored size.
    pub height: u32,
    /// EXIF orientation, 1 when absent.
    pub orientation: u16,
    /// The file says where it was taken (EXIF GPS, XMP, a secondary image).
    pub has_gps: bool,
    /// EXIF of any kind.
    pub has_exif: bool,
    /// EXIF carries a thumbnail (JPEG or strips).
    pub has_thumbnail: bool,
    /// Where the EXIF JPEG thumbnail lies in the file.
    pub thumbnail: Option<Range<usize>>,
    /// Bytes after the end of the picture (after JPEG EOI, PNG IEND): a
    /// secondary image, a motion photo, or what a cropping tool left of the
    /// original (aCropalypse).
    pub trailer: usize,
    /// Kinds of metadata present, by jpegmeta's names (`exif`, `xmp`, ...).
    pub metadata: Vec<&'static str>,
    /// The camera make and model, if written.
    pub camera: Option<String>,
}

/// Metadata kinds a copy for someone else must not carry.
const PRIVATE: [Kind; 7] = [Kind::Exif, Kind::Xmp, Kind::Iptc, Kind::Comment, Kind::Mpf, Kind::Trailer, Kind::Other];

/// Reads `d`. HEIC and AVIF are recognised (the page asks for JPEG then).
pub fn facts(d: &[u8]) -> Result<Facts, String> {
    let i = jpegmeta::inspect(d).map_err(|e| e.to_string())?;
    let mut metadata: Vec<&'static str> = Vec::new();
    for s in &i.segments {
        if PRIVATE.contains(&s.kind) || s.kind == Kind::Icc {
            let n = s.kind.name();
            if !metadata.contains(&n) {
                metadata.push(n);
            }
        }
    }
    let camera = match (&i.make, &i.model) {
        (Some(a), Some(b)) if b.starts_with(a.as_str()) => Some(b.clone()),
        (Some(a), Some(b)) => Some(format!("{a} {b}")),
        (Some(a), None) | (None, Some(a)) => Some(a.clone()),
        _ => None,
    };
    Ok(Facts {
        format: i.format.name(),
        width: i.width,
        height: i.height,
        orientation: i.orientation.unwrap_or(1),
        has_gps: i.has_gps,
        has_exif: i.has(Kind::Exif),
        has_thumbnail: i.has_thumbnail,
        thumbnail: jpegmeta::thumbnail(d),
        trailer: i.bytes_of(Kind::Trailer),
        metadata,
        camera,
    })
}

impl Facts {
    /// The facts as JSON for the page.
    pub fn to_json(&self) -> String {
        let mut s = String::from("{\"format\":");
        push_str(&mut s, self.format);
        let _ = write!(
            s,
            ",\"width\":{},\"height\":{},\"orientation\":{},\"has_gps\":{},\"has_exif\":{},\"has_thumbnail\":{},\"thumbnail\":",
            self.width, self.height, self.orientation, self.has_gps, self.has_exif, self.has_thumbnail
        );
        match &self.thumbnail {
            Some(r) => {
                let _ = write!(s, "[{},{}]", r.start, r.end);
            }
            None => s.push_str("null"),
        }
        let _ = write!(s, ",\"trailer\":{},\"metadata\":[", self.trailer);
        for (k, m) in self.metadata.iter().enumerate() {
            if k > 0 {
                s.push(',');
            }
            push_str(&mut s, m);
        }
        s.push_str("],\"camera\":");
        match &self.camera {
            Some(c) => push_str(&mut s, c),
            None => s.push_str("null"),
        }
        s.push('}');
        s
    }
}

/// The name a verdict goes by in JSON and in the page.
pub fn kind_id(k: &BoxKind) -> &'static str {
    match k {
        BoxKind::Opaque { .. } => "opaque",
        BoxKind::SemiTransparent => "semi-transparent",
        BoxKind::Mosaic { .. } => "mosaic",
        BoxKind::Blurred => "blurred",
        BoxKind::NotMasked => "not-masked",
    }
}

/// One judged box.
#[derive(Clone, Debug, PartialEq)]
pub struct Judged {
    /// The box.
    pub rect: Rect,
    /// maskcheck's verdict and measurements.
    pub report: BoxReport,
    /// Found by `find_boxes` (not marked by the user).
    pub found: bool,
}

fn rect_json(s: &mut String, r: &Rect) {
    let _ = write!(s, "[{},{},{},{}]", r.x, r.y, r.w, r.h);
}

/// Judges `boxes` of `img`; with none given, the boxes `find_boxes` finds.
/// `lossless`: a PNG or screenshot, where only one exact grey value is opaque.
pub fn judge(img: &Gray, boxes: &[Rect], lossless: bool) -> Vec<Judged> {
    let floor = if lossless { NoiseFloor::LOSSLESS } else { NoiseFloor::JPEG };
    if boxes.is_empty() {
        return maskcheck::find_boxes(img)
            .into_iter()
            .map(|(r, _)| Judged { rect: r, report: maskcheck::box_report(img, r, floor), found: true })
            .collect();
    }
    boxes.iter().map(|&r| Judged { rect: r, report: maskcheck::box_report(img, r, floor), found: false }).collect()
}

/// Judged boxes as JSON.
pub fn judged_json(v: &[Judged]) -> String {
    let mut s = String::from("{\"boxes\":[");
    for (k, j) in v.iter().enumerate() {
        if k > 0 {
            s.push(',');
        }
        s.push_str("{\"rect\":");
        rect_json(&mut s, &j.rect);
        let r = &j.report;
        let _ = write!(s, ",\"kind\":\"{}\",\"safe\":{},\"found\":{}", kind_id(&r.kind), r.kind.is_opaque(), j.found);
        match r.kind {
            BoxKind::Opaque { luma } => {
                let _ = write!(s, ",\"luma\":{luma}");
            }
            BoxKind::Mosaic { block } => {
                let _ = write!(s, ",\"block\":{block}");
            }
            _ => {}
        }
        let _ = write!(s, ",\"std\":{:.3},\"sharpness\":{:.3}}}", r.inner_std, r.sharpness);
    }
    s.push_str("]}");
    s
}

/// The boxes whose contents the thumbnail still shows.
pub fn thumb_leak(main: &Gray, thumb: &Gray, boxes: &[Rect]) -> Vec<Rect> {
    maskcheck::thumb_leak(main, thumb, boxes)
}

/// The kind of copy being saved.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Out {
    /// JPEG from the canvas.
    Jpeg,
    /// PNG from the canvas.
    Png,
}

/// One line of the check before download.
#[derive(Clone, Debug, PartialEq)]
pub struct Check {
    /// `format`, `metadata`, `gps`, `thumbnail`, `trailer`, `box`, and for
    /// PDF `pdf-open`, `pdf-pages`, `pdf-text`, `pdf-image`, `lock`.
    pub id: &'static str,
    /// Passed.
    pub ok: bool,
    /// For a box: which one; otherwise what was found, in English for logs.
    pub detail: String,
}

/// Checks the bytes of a picture about to be saved: the format asked for,
/// no private metadata, no location, no thumbnail, nothing after the end,
/// and every box in `boxes` opaque in `gray` (the browser's decoding of
/// these very bytes).
pub fn check_picture(file: &[u8], out: Out, gray: &Gray, boxes: &[Rect]) -> Vec<Check> {
    let mut v = Vec::new();
    let info = jpegmeta::inspect(file);
    let want = match out {
        Out::Jpeg => Format::Jpeg,
        Out::Png => Format::Png,
    };
    let Ok(i) = info else {
        v.push(Check { id: "format", ok: false, detail: String::from("not a picture this checker reads") });
        return v;
    };
    v.push(Check { id: "format", ok: i.format == want, detail: String::from(i.format.name()) });
    // bytes after the end have their own line
    let private: Vec<&str> = i.segments.iter().filter(|s| PRIVATE.contains(&s.kind) && s.kind != Kind::Trailer).map(|s| s.kind.name()).collect();
    v.push(Check { id: "metadata", ok: private.is_empty(), detail: private.join(",") });
    v.push(Check { id: "gps", ok: !i.has_gps, detail: String::new() });
    v.push(Check { id: "thumbnail", ok: !i.has_thumbnail, detail: String::new() });
    let trailer = i.bytes_of(Kind::Trailer);
    v.push(Check { id: "trailer", ok: trailer == 0, detail: if trailer > 0 { format!("{trailer} bytes") } else { String::new() } });
    let size_ok = gray.w as u32 == i.width && gray.h as u32 == i.height;
    if !size_ok {
        v.push(Check { id: "pixels", ok: false, detail: format!("decoded {}x{}, file says {}x{}", gray.w, gray.h, i.width, i.height) });
    }
    let floor = if out == Out::Png { NoiseFloor::LOSSLESS } else { NoiseFloor::JPEG };
    for r in boxes {
        let rep = maskcheck::box_report(gray, *r, floor);
        let mut d = String::new();
        rect_json(&mut d, r);
        let _ = write!(d, " {} std {:.3}", kind_id(&rep.kind), rep.inner_std);
        v.push(Check { id: "box", ok: size_ok && rep.kind.is_opaque(), detail: d });
    }
    v
}

/// Checks as JSON: `{"ok": all passed, "checks": [...]}`.
pub fn checks_json(v: &[Check]) -> String {
    let all = !v.is_empty() && v.iter().all(|c| c.ok);
    let mut s = format!("{{\"ok\":{all},\"checks\":[");
    for (k, c) in v.iter().enumerate() {
        if k > 0 {
            s.push(',');
        }
        let _ = write!(s, "{{\"id\":\"{}\",\"ok\":{},\"detail\":", c.id, c.ok);
        push_str(&mut s, &c.detail);
        s.push('}');
    }
    s.push_str("]}");
    s
}
