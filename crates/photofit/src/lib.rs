//! 사진 용량·규격 맞추기 (photofit): the product around [`jpegmeta`] and [`zipkit`].
//!
//! The browser does the pixel work (decode, crop, resize, JPEG encode with
//! `OffscreenCanvas`); this crate does everything that must be exact and
//! testable, for the command line and the WebAssembly module of the offline page:
//!
//! - [`specs`]: the ID-photo specs (one data file), centimetres and DPI to pixels,
//!   the head-size guide;
//! - [`plan`]: the target of one job (pixels, DPI, upload limit in bytes);
//! - [`inspect`]: what a dropped photo carries (location, camera data, size,
//!   orientation; HEIC recognised so the page can explain the iPhone setting);
//! - [`clean`]: remove location (or all camera data) **without re-encoding**,
//!   and check that the image data bytes did not change;
//! - [`finish`]: the last step after the browser's encoder: nothing but the
//!   picture, and the DPI of the spec written in;
//! - [`zip`]: many results in one archive with Korean names.
//!
//! Every operation takes bytes and a JSON options object and returns a JSON
//! metadata object and bytes, which is exactly what crosses the WebAssembly
//! boundary (`[u32 LE: JSON length][JSON][bytes]`, see `wasm`).
#![deny(unsafe_code)]

pub mod json;
pub mod specs;
#[cfg(target_arch = "wasm32")]
pub mod wasm;

use jpegmeta::{ExifMode, Format, Info, Kind, Notice, StripOptions};
use json::{Json, push_str};
use specs::Guide;

/// An operation's result: metadata (a JSON object) and the bytes it produced.
pub struct Output {
    /// JSON object text.
    pub meta: String,
    /// The bytes produced (a photo or an archive; empty on error).
    pub data: Vec<u8>,
}

impl Output {
    /// True when the metadata is an error object.
    pub fn is_error(&self) -> bool {
        self.meta.starts_with("{\"error\":")
    }
}

/// An error object `{"error":code,"message":text}`.
pub fn error(code: &str, message: &str) -> Output {
    let mut m = String::from("{\"error\":");
    push_str(&mut m, code);
    m.push_str(",\"message\":");
    push_str(&mut m, message);
    m.push('}');
    Output { meta: m, data: Vec::new() }
}

/// The error code and the Korean sentence the page shows for an engine error.
pub fn engine_error(e: jpegmeta::Error) -> (&'static str, String) {
    use jpegmeta::Error as E;
    match e {
        E::UnknownFormat => ("format", "사진 파일이 아니에요. JPG, PNG, WebP 사진을 넣어 주세요.".into()),
        E::Unsupported(Format::Heic) => ("heic", HEIC_HELP.into()),
        E::Unsupported(f) => (
            "unsupported",
            format!(
                "{} 파일은 화질 그대로 정리할 수 없어요. 규격 맞추기로 새로 만들면 정보가 모두 빠져요.",
                f.name().to_uppercase()
            ),
        ),
        E::Truncated(_) => ("truncated", "파일이 중간에 잘려 있어요. 사진을 다시 받아서 넣어 보세요.".into()),
        E::Corrupt(_) | E::TooManySegments => ("corrupt", "파일 구조가 망가져 있어 열 수 없어요.".into()),
        E::BadDpi => ("dpi", "DPI는 1에서 65535 사이여야 해요.".into()),
    }
}

/// What the page says about a HEIC photo.
pub const HEIC_HELP: &str = "아이폰 HEIC 사진이에요. 이 형식은 대부분의 브라우저가 열지 못해요. 아이폰 설정 > 카메라 > 포맷에서 '높은 호환성'을 고르면 다음부터 JPG로 찍혀요. 이미 찍은 사진은 설정 > 사진 > 'Mac 또는 PC로 전송'을 '자동'으로 두고 컴퓨터로 옮기면 JPG로 바뀌어요.";

// ------------------------------------------------------------------ plan

/// What one job produces.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Target {
    /// Spec id, `custom` or `original`.
    pub id: String,
    /// Korean name.
    pub name: String,
    /// Pixel width (0 for `original`: the photo's own size).
    pub w: u32,
    /// Pixel height (0 for `original`).
    pub h: u32,
    /// DPI written into the result (0: leave it out).
    pub dpi: u32,
    /// Printed width in tenths of a millimetre (0 when unknown).
    pub w_mm10: u32,
    /// Printed height in tenths of a millimetre.
    pub h_mm10: u32,
    /// Upload limit in KB (1 KB = 1000 bytes; 0 = none).
    pub kb: u32,
    /// Head guide.
    pub guide: Option<Guide>,
    /// What the rule says.
    pub rule: String,
    /// Where it comes from.
    pub source: String,
}

impl Target {
    /// The byte limit: `kb × 1000`, which is also under `kb × 1024`, so the file
    /// passes whichever kilobyte the upload form means. 0 = no limit.
    pub fn limit(&self) -> u64 {
        self.kb as u64 * 1000
    }
}

/// Pixel and size bounds for custom sizes.
pub const MAX_SIDE: u32 = 8000;
/// Smallest side.
pub const MIN_SIDE: u32 = 16;
/// Largest picture (pixels): browsers refuse bigger canvases on phones.
pub const MAX_PIXELS: u64 = 40_000_000;

fn num(o: &Json, k: &str) -> Option<f64> {
    match o.get(k) {
        Some(Json::Num(n)) if n.is_finite() => Some(*n),
        Some(Json::Str(s)) => s.trim().replace(',', ".").parse::<f64>().ok().filter(|n| n.is_finite()),
        _ => None,
    }
}

/// The target for `opts`: `{"spec":"passport","kb":200}`, or
/// `{"spec":"custom","unit":"cm","w":3.5,"h":4.5,"dpi":300,"kb":200}`
/// (`unit` `px` takes pixels), or `{"spec":"original","kb":500}` (keep the size,
/// only the file size goes down). Errors are `(code, Korean sentence)`.
pub fn plan(o: &Json) -> Result<Target, (&'static str, String)> {
    let id = o.get("spec").and_then(Json::as_str).unwrap_or("passport");
    let kb = match num(o, "kb") {
        None => None,
        Some(0.0) => Some(0),
        Some(k) if (10.0..=50_000.0).contains(&k) => Some(k.round() as u32),
        Some(_) => return Err(("kb", "용량 상한은 10KB에서 50,000KB 사이로 적어 주세요.".into())),
    };
    let mut t = match id {
        "custom" => custom(o)?,
        "original" => {
            let dpi = match num(o, "dpi") {
                None => 0,
                Some(d) if (50.0..=1200.0).contains(&d) => d.round() as u32,
                Some(_) => return Err(("dpi", "DPI는 50에서 1200 사이로 적어 주세요.".into())),
            };
            Target {
                id: "original".into(),
                name: "크기 그대로".into(),
                w: 0,
                h: 0,
                dpi,
                w_mm10: 0,
                h_mm10: 0,
                kb: 500,
                guide: None,
                rule: "사진 크기는 그대로 두고 용량만 줄여요. 상한에 못 맞추면 크기를 조금씩 줄여요.".into(),
                source: String::new(),
            }
        }
        _ => {
            let s = specs::find(id).ok_or(("spec", "모르는 규격이에요.".to_string()))?;
            Target {
                id: s.id.into(),
                name: s.name.into(),
                w: s.w,
                h: s.h,
                dpi: s.dpi,
                w_mm10: s.w_mm10,
                h_mm10: s.h_mm10,
                kb: s.kb,
                guide: s.guide,
                rule: s.rule.into(),
                source: s.source.into(),
            }
        }
    };
    if let Some(k) = kb {
        t.kb = k;
    }
    Ok(t)
}

fn custom(o: &Json) -> Result<Target, (&'static str, String)> {
    let dpi = num(o, "dpi").unwrap_or(300.0);
    if !(50.0..=1200.0).contains(&dpi) {
        return Err(("dpi", "DPI는 50에서 1200 사이로 적어 주세요.".into()));
    }
    let dpi = dpi.round() as u32;
    let (w, h) = (num(o, "w"), num(o, "h"));
    let (Some(w), Some(h)) = (w, h) else {
        return Err(("size", "가로와 세로를 숫자로 적어 주세요.".into()));
    };
    let unit = o.get("unit").and_then(Json::as_str).unwrap_or("cm");
    let (wp, hp, wm, hm) = match unit {
        "px" => {
            if w.fract() != 0.0 || h.fract() != 0.0 {
                return Err(("size", "픽셀은 정수로 적어 주세요.".into()));
            }
            if !(MIN_SIDE as f64..=MAX_SIDE as f64).contains(&w) || !(MIN_SIDE as f64..=MAX_SIDE as f64).contains(&h) {
                return Err(("size", format!("픽셀은 {MIN_SIDE}에서 {MAX_SIDE} 사이로 적어 주세요.")));
            }
            let (w, h) = (w as u32, h as u32);
            (w, h, specs::px_to_mm10(w, dpi), specs::px_to_mm10(h, dpi))
        }
        "cm" | "mm" => {
            let f = if unit == "cm" { 100.0 } else { 10.0 };
            let (wm, hm) = ((w * f).round(), (h * f).round());
            if !(50.0..=6000.0).contains(&wm) || !(50.0..=6000.0).contains(&hm) {
                return Err(("size", "길이는 0.5cm에서 60cm 사이로 적어 주세요.".into()));
            }
            let (wm, hm) = (wm as u32, hm as u32);
            let (wp, hp) = (specs::mm10_to_px(wm, dpi), specs::mm10_to_px(hm, dpi));
            if !(MIN_SIDE..=MAX_SIDE).contains(&wp) || !(MIN_SIDE..=MAX_SIDE).contains(&hp) {
                return Err((
                    "size",
                    format!(
                        "이 길이와 DPI로는 {wp}×{hp}픽셀이 돼요. 한 변이 {MIN_SIDE}~{MAX_SIDE}픽셀이 되게 DPI를 바꿔 주세요."
                    ),
                ));
            }
            (wp, hp, wm, hm)
        }
        _ => return Err(("unit", "단위는 cm, mm, px 중 하나예요.".into())),
    };
    if wp as u64 * hp as u64 > MAX_PIXELS {
        return Err(("size", "사진이 너무 커요. 4천만 화소 이하로 적어 주세요.".into()));
    }
    Ok(Target {
        id: "custom".into(),
        name: "직접 입력".into(),
        w: wp,
        h: hp,
        dpi,
        w_mm10: wm,
        h_mm10: hm,
        kb: 200,
        guide: None,
        rule: String::new(),
        source: String::new(),
    })
}

fn ratio(m: &mut String, x: u32, of: u32) {
    // four decimals are a tenth of a pixel on any photo this tool makes
    let r = (x as f64 / of as f64 * 10000.0).round() / 10000.0;
    m.push_str(&format!("{r}"));
}

/// Target as JSON: `{"id","name","w","h","dpi","w_mm10","h_mm10","cm":"3.5×4.5","kb","limit",
/// "guide":{"kind","top","chin_min","chin_max","head_min_mm","head_max_mm"}|null,"rule","source"}`;
/// guide numbers are fractions of the photo height from the top.
pub fn target_json(t: &Target) -> String {
    let mut m = String::from("{\"id\":");
    push_str(&mut m, &t.id);
    m.push_str(",\"name\":");
    push_str(&mut m, &t.name);
    m.push_str(&format!(
        ",\"w\":{},\"h\":{},\"dpi\":{},\"w_mm10\":{},\"h_mm10\":{},\"cm\":",
        t.w, t.h, t.dpi, t.w_mm10, t.h_mm10
    ));
    if t.w_mm10 > 0 {
        push_str(&mut m, &format!("{}×{}", specs::cm_text(t.w_mm10), specs::cm_text(t.h_mm10)));
    } else {
        m.push_str("null");
    }
    m.push_str(&format!(",\"kb\":{},\"limit\":{},\"guide\":", t.kb, t.limit()));
    match t.guide {
        Some(g) if t.h_mm10 > 0 => {
            m.push_str("{\"kind\":");
            push_str(&mut m, g.kind);
            m.push_str(",\"top\":");
            ratio(&mut m, g.top, t.h_mm10);
            m.push_str(",\"chin_min\":");
            ratio(&mut m, g.top + g.head_min, t.h_mm10);
            m.push_str(",\"chin_max\":");
            ratio(&mut m, g.top + g.head_max, t.h_mm10);
            m.push_str(&format!(",\"head_min_mm10\":{},\"head_max_mm10\":{}}}", g.head_min, g.head_max));
        }
        _ => m.push_str("null"),
    }
    m.push_str(",\"rule\":");
    push_str(&mut m, &t.rule);
    m.push_str(",\"source\":");
    push_str(&mut m, &t.source);
    m.push('}');
    m
}

/// Every spec as JSON targets: `{"specs":[target,..]}` (see [`target_json`]).
pub fn specs_json() -> String {
    let mut m = String::from("{\"specs\":[");
    for (i, s) in specs::all().iter().enumerate() {
        if i > 0 {
            m.push(',');
        }
        let t = plan(&Json::Obj(vec![("spec".into(), Json::Str(s.id.into()))])).expect("listed spec");
        m.push_str(&target_json(&t));
    }
    m.push_str("]}");
    m
}

// ------------------------------------------------------------------ inspect

/// Formats a browser can draw on a canvas (HEIC, TIFF: no, outside Safari).
pub fn browser_opens(f: Format) -> bool {
    matches!(f, Format::Jpeg | Format::Png | Format::WebP | Format::Gif | Format::Bmp | Format::Avif)
}

/// Bytes that are not the picture and that this tool removes in the fit mode.
pub fn meta_bytes(i: &Info) -> usize {
    [Kind::Exif, Kind::Xmp, Kind::Iptc, Kind::Comment, Kind::Mpf, Kind::Trailer, Kind::Other]
        .iter()
        .map(|&k| i.bytes_of(k))
        .sum()
}

/// A short report the page shows:
/// `{"format","width","height","orientation","dpi","gps","position","exif","xmp","iptc","comment",
///   "icc","trailer","thumbnail","meta_bytes","browser","editable","heic"}`.
pub fn summary(i: &Info) -> String {
    let mut m =
        format!("{{\"format\":\"{}\",\"width\":{},\"height\":{},\"orientation\":", i.format.name(), i.width, i.height);
    match i.orientation {
        Some(o) => m.push_str(&o.to_string()),
        None => m.push_str("null"),
    }
    m.push_str(",\"dpi\":");
    match i.dpi {
        Some(d) if d.x.is_finite() && d.x > 0.0 => m.push_str(&format!("{}", d.x.round())),
        _ => m.push_str("null"),
    }
    let flags = [
        ("gps", i.has_gps),
        ("position", i.gps.is_some()),
        ("exif", i.has(Kind::Exif)),
        ("xmp", i.has(Kind::Xmp)),
        ("iptc", i.has(Kind::Iptc)),
        ("comment", i.has(Kind::Comment)),
        ("icc", i.has(Kind::Icc)),
        ("trailer", i.has(Kind::Trailer) || i.has(Kind::Mpf)),
        ("thumbnail", i.has_thumbnail),
        ("browser", browser_opens(i.format)),
        ("editable", i.format.editable()),
        ("heic", i.format == Format::Heic),
    ];
    for (k, v) in flags {
        m.push_str(&format!(",\"{k}\":{v}"));
    }
    m.push_str(&format!(",\"meta_bytes\":{}}}", meta_bytes(i)));
    m
}

/// What a dropped file is. Metadata `{"summary":{..},"info":{jpegmeta report}}`, no bytes.
pub fn inspect(input: &[u8]) -> Output {
    match jpegmeta::inspect(input) {
        Ok(i) => Output { meta: format!("{{\"summary\":{},\"info\":{}}}", summary(&i), i.to_json()), data: Vec::new() },
        Err(e) => {
            let (c, s) = engine_error(e);
            error(c, &s)
        }
    }
}

// ------------------------------------------------------------------ clean

/// What [`clean`] removes: `location` (GPS, XMP, data after the image; camera
/// data, date and orientation stay) or `all` (everything but the picture, its
/// colour profile and the orientation).
pub fn clean_options(mode: &str) -> Option<StripOptions> {
    match mode {
        "location" => Some(StripOptions::location_only()),
        "all" => Some(StripOptions { exif: ExifMode::OrientationOnly, ..StripOptions::default() }),
        _ => None,
    }
}

fn seg_list(m: &mut String, segs: &[jpegmeta::Seg]) {
    m.push('[');
    for (i, s) in segs.iter().enumerate() {
        if i > 0 {
            m.push(',');
        }
        m.push('[');
        push_str(m, s.kind.name());
        m.push(',');
        push_str(m, &s.id.name());
        m.push_str(&format!(",{}]", s.len));
    }
    m.push(']');
}

/// Remove location (or all camera data) without re-encoding. Options
/// `{"mode":"location"|"all","dpi":n}` (`dpi` 0 or absent: leave it). Metadata
/// `{"before":summary,"after":summary,"removed":[[kind,id,len],..],"edited":[..],
///   "notices":[..],"pixels_same":bool,"size_before","size_after"}`; bytes: the new file.
pub fn clean(input: &[u8], o: &Json) -> Output {
    let mode = o.get("mode").and_then(Json::as_str).unwrap_or("location");
    let Some(opts) = clean_options(mode) else {
        return error("mode", "mode는 location 또는 all이에요.");
    };
    let dpi = o.get("dpi").and_then(Json::as_usize).unwrap_or(0);
    let run = || -> Result<(Info, jpegmeta::Stripped, Vec<u8>, Info, bool), jpegmeta::Error> {
        let before = jpegmeta::inspect(input)?;
        let r = jpegmeta::strip_report(input, &opts)?;
        let data = if dpi > 0 && matches!(before.format, Format::Jpeg | Format::Png) {
            jpegmeta::set_dpi(&r.data, dpi.min(65535) as u16)?
        } else {
            r.data.clone()
        };
        let after = jpegmeta::inspect(&data)?;
        let same = jpegmeta::pixel_bytes(input)? == jpegmeta::pixel_bytes(&data)?;
        Ok((before, r, data, after, same))
    };
    let (before, r, data, after, same) = match run() {
        Ok(x) => x,
        Err(e) => {
            let (c, s) = engine_error(e);
            return error(c, &s);
        }
    };
    let mut m = String::from("{\"mode\":");
    push_str(&mut m, mode);
    m.push_str(&format!(",\"before\":{},\"after\":{},\"removed\":", summary(&before), summary(&after)));
    seg_list(&mut m, &r.removed);
    m.push_str(",\"edited\":");
    seg_list(&mut m, &r.edited);
    m.push_str(",\"notices\":[");
    for (i, n) in r.notices.iter().enumerate() {
        if i > 0 {
            m.push(',');
        }
        match n {
            Notice::OrientationDropped(o) => m.push_str(&format!("\"orientation_dropped:{o}\"")),
            Notice::GpsRemains => m.push_str("\"gps_remains\""),
        }
    }
    m.push_str(&format!("],\"pixels_same\":{same},\"size_before\":{},\"size_after\":{}}}", input.len(), data.len()));
    Output { meta: m, data }
}

// ------------------------------------------------------------------ finish

/// The last step for a photo the browser encoded: keep nothing but the picture
/// (the canvas writes no EXIF, but a check costs nothing) and write the spec's
/// DPI. Options `{"dpi":n}` (0: none). Metadata: the [`summary`] of the result
/// plus `"size"` and `"clean"` (no location, no camera data, no XMP, no trailer).
pub fn finish(input: &[u8], o: &Json) -> Output {
    let dpi = o.get("dpi").and_then(Json::as_usize).unwrap_or(0);
    let run = || -> Result<(Vec<u8>, Info), jpegmeta::Error> {
        let info = jpegmeta::inspect(input)?;
        if info.format != Format::Jpeg && info.format != Format::Png {
            return Err(jpegmeta::Error::Unsupported(info.format));
        }
        let mut d = jpegmeta::strip(input, &StripOptions::default())?;
        if dpi > 0 {
            d = jpegmeta::set_dpi(&d, dpi.min(65535) as u16)?;
        }
        let after = jpegmeta::inspect(&d)?;
        Ok((d, after))
    };
    match run() {
        Ok((d, i)) => {
            let clean = !i.has_gps && meta_bytes(&i) == 0;
            let s = summary(&i);
            let m = format!("{},\"size\":{},\"clean\":{clean}}}", &s[..s.len() - 1], d.len());
            Output { meta: m, data: d }
        }
        Err(e) => {
            let (c, s) = engine_error(e);
            error(c, &s)
        }
    }
}

// ------------------------------------------------------------------ zip

/// A file name safe in a ZIP entry on Windows and macOS: no folders, no
/// characters Windows refuses, not empty, at most 120 characters.
pub fn safe_name(name: &str) -> String {
    let base = name.rsplit(['/', '\\']).next().unwrap_or(name);
    let mut s: String = base
        .chars()
        .map(|c| if c.is_control() || matches!(c, ':' | '*' | '?' | '"' | '<' | '>' | '|') { '_' } else { c })
        .collect();
    s = s.trim().trim_matches('.').to_string();
    if s.chars().count() > 120 {
        let ext: String = s.rsplit_once('.').map(|(_, e)| e.chars().take(8).collect()).unwrap_or_default();
        let keep = 120 - ext.chars().count() - 1;
        s = s.chars().take(keep).collect::<String>() + "." + &ext;
    }
    if s.is_empty() { "photo.jpg".into() } else { s }
}

/// Pack files into one ZIP (UTF-8 names, JPEG stored as is). Input: the files
/// one after another; options `{"files":[[name,length],..]}`. Repeated names
/// get ` (2)`, ` (3)` before the extension. Metadata `{"count","size","names"}`.
pub fn zip(input: &[u8], o: &Json) -> Output {
    let Some(files) = o.get("files").and_then(Json::as_arr) else {
        return error("files", "files 목록이 없어요.");
    };
    let mut w = zipkit::write::Writer::new();
    let mut names: Vec<String> = Vec::new();
    let mut at = 0usize;
    for f in files {
        let (Some(name), Some(len)) = (
            f.as_arr().and_then(|a| a.first()).and_then(Json::as_str),
            f.as_arr().and_then(|a| a.get(1)).and_then(Json::as_usize),
        ) else {
            return error("files", "files의 항목은 [이름, 길이]예요.");
        };
        let Some(data) = input.get(at..at.saturating_add(len)) else {
            return error("files", "길이의 합이 입력보다 길어요.");
        };
        at += len;
        let mut n = safe_name(name);
        if names.iter().any(|x| x.eq_ignore_ascii_case(&n)) {
            let (stem, ext) = match n.rsplit_once('.') {
                Some((s, e)) => (s.to_string(), format!(".{e}")),
                None => (n.clone(), String::new()),
            };
            let mut k = 2;
            while names.iter().any(|x| x.eq_ignore_ascii_case(&format!("{stem} ({k}){ext}"))) {
                k += 1;
            }
            n = format!("{stem} ({k}){ext}");
        }
        if let Err(e) = w.add_file(n.as_bytes(), data, &zipkit::write::FileOptions::default()) {
            return error("zip", &format!("{e:?}"));
        }
        names.push(n);
    }
    if at != input.len() {
        return error("files", "길이의 합이 입력과 달라요.");
    }
    let data = w.finish(b"");
    let mut m = format!("{{\"count\":{},\"size\":{},\"names\":[", names.len(), data.len());
    for (i, n) in names.iter().enumerate() {
        if i > 0 {
            m.push(',');
        }
        push_str(&mut m, n);
    }
    m.push_str("]}");
    Output { meta: m, data }
}

// ------------------------------------------------------------------ dispatch

/// Run an operation by name with JSON options text: `specs`, `plan`,
/// `inspect`, `clean`, `finish`, `zip`.
pub fn run(op: &str, input: &[u8], opts: &[u8]) -> Output {
    let o = match std::str::from_utf8(opts).map_err(|e| e.to_string()).and_then(json::parse) {
        Ok(o) => o,
        Err(e) => return error("options", &e),
    };
    match op {
        "specs" => Output { meta: specs_json(), data: Vec::new() },
        "plan" => match plan(&o) {
            Ok(t) => Output { meta: target_json(&t), data: Vec::new() },
            Err((c, s)) => error(c, &s),
        },
        "inspect" => inspect(input),
        "clean" => clean(input, &o),
        "finish" => finish(input, &o),
        "zip" => zip(input, &o),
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
