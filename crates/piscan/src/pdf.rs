//! PDF: pdfpages reads the file (cross-reference, object streams, filters,
//! inherited page entries), the code below hands every page to pdftext as
//! plain data (copied from doccompare, which keeps its own WebAssembly
//! exports), and pdftext gives the lines and the tables of each page.
//!
//! A locked PDF opens when its user password is empty (files that only
//! restrict printing or copying) or with the password the user typed
//! (lockkit; nothing is guessed). A page of pictures and no text is a scan:
//! it is counted and said, and a file of nothing but scans is not read.

use crate::{Collector, FileReport, Settings, Why};
use lockkit::pdf::{self as lk, EncryptDict as LkDict, Value};
use pdfpages::{Dict, Kind as HookKind, Obj};
use pdftext::{Encoding, FontInput, FontKind, FormInput, GState, ImageInput, PageInput, Resources, WItem};

/// Deepest form XObject nesting copied into a page (pdftext follows 8).
const DEPTH: usize = 8;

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

fn kind(k: HookKind) -> lk::Kind {
    match k {
        HookKind::String => lk::Kind::String,
        HookKind::Stream => lk::Kind::Stream,
    }
}

/// Opens the file; the note says when a password (empty or typed) was used.
fn open(bytes: &[u8], password: Option<&str>) -> Result<(pdfpages::Doc, Option<&'static str>), (Why, String)> {
    let ed = match pdfpages::encryption(bytes) {
        Ok(e) => e,
        Err(e) => return Err((Why::Damaged, e.to_string())),
    };
    let Some(ed) = ed else {
        return pdfpages::Doc::open(bytes).map(|d| (d, None)).map_err(|e| (Why::Damaged, e.to_string()));
    };
    let d = LkDict::from_value(&to_value(&Obj::Dict(ed.dict))).map_err(|e| (Why::Unsupported, e.to_string()))?;
    let id0 = ed.id.first().map_or(&[][..], Vec::as_slice);
    // An empty user password: anyone may open the file, only printing or copying is restricted.
    let (fk, note) = match lk::open_key(&d, id0, "") {
        Ok(k) => (k, None),
        Err(lockkit::Error::WrongPassword) => match password {
            None => return Err((Why::Locked, String::new())),
            Some(pw) => match lk::open_key(&d, id0, pw) {
                Ok(k) => (k, Some("암호를 넣어 열었어요")),
                Err(lockkit::Error::WrongPassword) => return Err((Why::WrongPassword, String::new())),
                Err(e) => return Err((Why::Unsupported, e.to_string())),
            },
        },
        Err(e) => return Err((Why::Unsupported, e.to_string())),
    };
    let dec = lk::object_decryptor(&fk);
    let hook = |n: u32, g: u16, k: HookKind, b: &[u8]| dec(n, g, kind(k), b);
    pdfpages::Doc::open_with(bytes, &hook).map(|doc| (doc, note)).map_err(|e| (Why::Damaged, e.to_string()))
}

/// Reads the text and the tables of every page.
pub(crate) fn read(bytes: &[u8], s: &Settings) -> FileReport {
    let (pdf, note) = match open(bytes, s.password.as_deref()) {
        Ok(x) => x,
        Err((why, d)) => return FileReport::unread("pdf", why, &d),
    };
    let n = pdf.page_count();
    if n == 0 {
        return FileReport::unread("pdf", Why::Damaged, "no pages");
    }
    let opts = pdftext::Options::default();
    let mut c = Collector::new(s);
    let (mut scanned, mut with_text, mut unmapped, mut truncated) = (0usize, 0usize, 0u64, false);
    for i in 0..n {
        let t = pdftext::page(&page_input(&pdf, i), &opts);
        unmapped += u64::from(t.unmapped);
        truncated |= t.truncated;
        let lines = pdftext::lines(&t);
        if t.scanned && lines.is_empty() {
            scanned += 1;
        }
        if lines.is_empty() {
            continue;
        }
        with_text += 1;
        let page = i + 1;
        let text = lines.iter().map(|l| l.text.as_str()).collect::<Vec<_>>().join("\n");
        c.text(&text, &|_| format!("{page}쪽"));
        if t.rotate.rem_euclid(360) == 0 {
            for (k, tb) in pdftext::tables(&t, pdftext::Mode::Auto).iter().enumerate() {
                let rows: Vec<Vec<String>> =
                    tb.rows.iter().map(|r| r.iter().map(|cell| cell.text.clone()).collect()).collect();
                let k = k + 1;
                c.table(&rows, &|r, col| format!("{page}쪽 표 {k} ({}행 {}열)", r + 1, col + 1));
            }
        }
    }
    if with_text == 0 && scanned > 0 {
        return FileReport::unread("pdf", Why::Scanned, &format!("{n}쪽 모두 그림"));
    }
    let mut r = FileReport::new("pdf");
    if let Some(note) = note {
        r.notes.push(note.to_string());
    }
    if scanned > 0 {
        r.partial = true;
        r.notes.push(format!("{n}쪽 가운데 {scanned}쪽은 글자가 없는 그림(스캔)이라 읽지 못했어요"));
    }
    if with_text == 0 && scanned == 0 {
        r.notes.push(String::from("글자가 없는 PDF예요"));
    }
    if unmapped > 0 {
        r.notes.push(format!("글꼴에 글자 정보가 없어 읽지 못한 글자가 {unmapped}개 있어요"));
    }
    if truncated {
        r.partial = true;
        r.notes.push(String::from("너무 복잡한 쪽이 있어 일부만 읽었어요"));
    }
    r.hits = c.hits;
    r.chars = c.chars;
    r
}

// ---- pdfpages objects -> pdftext's page input (from doccompare)

fn page_input(pdf: &pdfpages::Doc, i: usize) -> PageInput {
    let info = pdf.page_info(i);
    let d = pdf.page_dict(i);
    PageInput {
        media_box: info.media_box,
        rotate: i32::from(info.rotate),
        content: pdf.page_contents(i).unwrap_or_default(),
        resources: d.get(b"Resources").map(|r| resources(pdf, r, 0, &[])).unwrap_or_default(),
    }
}

fn dict(pdf: &pdfpages::Doc, o: &Obj) -> Option<Dict> {
    match pdf.resolve(o) {
        Obj::Dict(d) | Obj::Stream(d) => Some(d),
        _ => None,
    }
}

fn num(pdf: &pdfpages::Doc, o: Option<&Obj>) -> Option<f64> {
    pdf.resolve(o?).as_f64().filter(|v| v.is_finite())
}

fn nums(pdf: &pdfpages::Doc, o: Option<&Obj>) -> Vec<f64> {
    match o.map(|o| pdf.resolve(o)) {
        Some(Obj::Array(a)) => a.iter().map(|x| num(pdf, Some(x)).unwrap_or(0.0)).collect(),
        _ => Vec::new(),
    }
}

fn name(pdf: &pdfpages::Doc, o: Option<&Obj>) -> Option<Vec<u8>> {
    pdf.resolve(o?).as_name().map(<[u8]>::to_vec)
}

/// The decoded data of a stream given by reference.
fn stream(pdf: &pdfpages::Doc, o: Option<&Obj>) -> Option<Vec<u8>> {
    let (n, _) = o?.as_ref()?;
    pdf.stream_decoded(n).ok()
}

fn resources(pdf: &pdfpages::Doc, o: &Obj, depth: usize, seen: &[u32]) -> Resources {
    let mut r = Resources::default();
    let Some(d) = dict(pdf, o) else { return r };
    if let Some(fonts) = d.get(b"Font").and_then(|f| dict(pdf, f)) {
        for (k, v) in fonts.iter() {
            if let Some(f) = dict(pdf, v) {
                r.fonts.push((k.to_vec(), font(pdf, &f)));
            }
        }
    }
    if let Some(xs) = d.get(b"XObject").and_then(|x| dict(pdf, x)) {
        for (k, v) in xs.iter() {
            let Some((n, _)) = v.as_ref() else { continue };
            let Some(Obj::Stream(x)) = pdf.get(n) else { continue };
            if x.get(b"Subtype").is_some_and(|s| pdf.resolve(s).is_name(b"Image")) {
                let w = num(pdf, x.get(b"Width")).unwrap_or(0.0) as u32;
                let h = num(pdf, x.get(b"Height")).unwrap_or(0.0) as u32;
                r.images.push((k.to_vec(), ImageInput { width: w, height: h }));
            } else if x.get(b"Subtype").is_some_and(|s| pdf.resolve(s).is_name(b"Form"))
                && depth < DEPTH
                && !seen.contains(&n)
            {
                let m = nums(pdf, x.get(b"Matrix"));
                let matrix =
                    if m.len() == 6 { [m[0], m[1], m[2], m[3], m[4], m[5]] } else { [1.0, 0.0, 0.0, 1.0, 0.0, 0.0] };
                let b = nums(pdf, x.get(b"BBox"));
                let bbox = (b.len() == 4).then(|| [b[0], b[1], b[2], b[3]]);
                let mut chain = seen.to_vec();
                chain.push(n);
                let res = x.get(b"Resources").map(|rr| resources(pdf, rr, depth + 1, &chain));
                let content = pdf.stream_decoded(n).unwrap_or_default();
                r.forms.push((k.to_vec(), FormInput { matrix, bbox, content, resources: res }));
            }
        }
    }
    if let Some(gs) = d.get(b"ExtGState").and_then(|g| dict(pdf, g)) {
        for (k, v) in gs.iter() {
            let Some(g) = dict(pdf, v) else { continue };
            let blend = match g.get(b"BM").map(|b| pdf.resolve(b)) {
                Some(Obj::Name(n)) => Some(n),
                Some(Obj::Array(a)) => a.first().and_then(|x| pdf.resolve(x).as_name().map(<[u8]>::to_vec)),
                _ => None,
            };
            let smask = g.get(b"SMask").is_some_and(|s| !pdf.resolve(s).is_name(b"None"));
            r.gstates.push((k.to_vec(), GState { ca: num(pdf, g.get(b"ca")), blend, smask }));
        }
    }
    r
}

fn font(pdf: &pdfpages::Doc, d: &Dict) -> FontInput {
    let subtype = match name(pdf, d.get(b"Subtype")).as_deref() {
        Some(b"Type0") => FontKind::Type0,
        Some(b"TrueType") => FontKind::TrueType,
        Some(b"Type1") => FontKind::Type1,
        Some(b"Type3") => FontKind::Type3,
        Some(b"MMType1") => FontKind::MMType1,
        _ => FontKind::Other,
    };
    let mut f = FontInput {
        subtype,
        base_font: name(pdf, d.get(b"BaseFont")).unwrap_or_default(),
        to_unicode: stream(pdf, d.get(b"ToUnicode")),
        ..FontInput::default()
    };
    let enc = d.get(b"Encoding");
    if subtype == FontKind::Type0 {
        f.encoding = match enc.map(|e| (e, pdf.resolve(e))) {
            Some((_, Obj::Name(n))) => Encoding::CMapName(n),
            Some((e, Obj::Stream(_))) => stream(pdf, Some(e)).map_or(Encoding::None, Encoding::EmbeddedCMap),
            _ => Encoding::None,
        };
        let desc = match d.get(b"DescendantFonts").map(|x| pdf.resolve(x)) {
            Some(Obj::Array(a)) => a.first().and_then(|x| dict(pdf, x)),
            _ => None,
        };
        if let Some(df) = desc {
            if let Some(Obj::Array(w)) = df.get(b"W").map(|w| pdf.resolve(w)) {
                for item in &w {
                    match pdf.resolve(item) {
                        Obj::Array(l) => {
                            f.cid_widths.push(WItem::List(l.iter().map(|x| num(pdf, Some(x)).unwrap_or(0.0)).collect()))
                        }
                        o => f.cid_widths.push(WItem::Num(o.as_f64().unwrap_or(0.0))),
                    }
                }
            }
            f.dw = num(pdf, df.get(b"DW"));
            if let Some(c) = df.get(b"CIDSystemInfo").and_then(|c| dict(pdf, c)) {
                let s =
                    |k: &[u8]| c.get(k).and_then(|v| pdf.resolve(v).as_str().map(<[u8]>::to_vec)).unwrap_or_default();
                let sup = num(pdf, c.get(b"Supplement")).unwrap_or(0.0) as i32;
                f.cid_system_info = Some((s(b"Registry"), s(b"Ordering"), sup));
            }
        }
    } else {
        f.encoding = match enc.map(|e| pdf.resolve(e)) {
            Some(Obj::Name(n)) => Encoding::Named(n),
            Some(Obj::Dict(e)) => {
                let mut diffs = Vec::new();
                let mut code = 0u32;
                if let Some(Obj::Array(a)) = e.get(b"Differences").map(|x| pdf.resolve(x)) {
                    for x in &a {
                        match pdf.resolve(x) {
                            Obj::Name(n) => {
                                diffs.push((code, n));
                                code = code.saturating_add(1);
                            }
                            o => code = o.as_f64().unwrap_or(0.0).max(0.0) as u32,
                        }
                    }
                }
                Encoding::Differences { base: name(pdf, e.get(b"BaseEncoding")), diffs }
            }
            _ => Encoding::None,
        };
        f.first_char = num(pdf, d.get(b"FirstChar")).unwrap_or(0.0).max(0.0) as u32;
        f.widths = nums(pdf, d.get(b"Widths"));
        let m = nums(pdf, d.get(b"FontMatrix"));
        f.font_matrix = (m.len() == 6).then(|| [m[0], m[1], m[2], m[3], m[4], m[5]]);
        if let Some(fd) = d.get(b"FontDescriptor").and_then(|x| dict(pdf, x)) {
            f.missing_width = num(pdf, fd.get(b"MissingWidth"));
            f.symbolic = num(pdf, fd.get(b"Flags")).is_some_and(|v| (v as i64) & 4 != 0);
        }
    }
    f
}
