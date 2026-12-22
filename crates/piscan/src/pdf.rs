//! PDF: pdfpages reads the file (cross-reference, object streams, filters,
//! inherited page entries), the code below hands every page to pdftext as
//! plain data (copied from doccompare, which keeps its own WebAssembly
//! exports), and pdftext gives the lines and the tables of each page.
//!
//! A locked PDF opens when its user password is empty (files that only
//! restrict printing or copying) or with the password the user typed
//! (lockkit; nothing is guessed).
//!
//! What was not read is counted and said: pages that are pictures (a scan, or
//! letters drawn as shapes), letters whose font does not tell their character,
//! pages that are damaged. A file of nothing else is not read. What stands
//! beside the pages is read too: notes, fields of a form, attached files.

use std::borrow::Cow;

use crate::read::{FEW_LETTERS, Reading};
use crate::{FileReport, Settings, Why, sweep};
use lockkit::pdf::{self as lk, EncryptDict as LkDict, Value};
use pdfpages::filters::{self, Filter};
use pdfpages::{Dict, Kind as HookKind, Obj};
use pdftext::{Encoding, FontInput, FontKind, FormInput, GState, ImageInput, PageInput, PaintOp, Resources, WItem};

/// Deepest form XObject nesting copied into a page (pdftext follows 8), and deepest dictionary
/// within an object looked at.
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

/// Reads the text and the tables of every page, and what the file holds beside them.
pub(crate) fn read(bytes: &[u8], s: &Settings, depth: u8) -> FileReport {
    let (pdf, note) = match open(bytes, s.password.as_deref()) {
        Ok(x) => x,
        Err((why, d)) => return FileReport::unread("pdf", why, &d),
    };
    let n = pdf.page_count();
    if n == 0 {
        return FileReport::unread("pdf", Why::Damaged, "no pages");
    }
    let note: Vec<String> = note.map(String::from).into_iter().collect();
    let opts = pdftext::Options::default();
    let mut d = Reading::new("pdf", s, depth);
    d.c.track = true;
    // the pages by what became of them, and the letters without a character
    let (mut read, mut pictures, mut nameless, mut damaged) = (0, 0, 0, 0);
    let (mut unmapped, mut images, mut truncated) = (0, false, false);
    for i in 0..n {
        let input = page_input(&pdf, i);
        let t = pdftext::page(&input, &opts);
        let letters = t.glyphs.iter().filter(|g| !g.ch.is_whitespace()).count();
        let unknown = t.glyphs.iter().filter(|g| g.ch == '\u{fffd}').count();
        let (letters, unknown) = (letters - unknown, unknown + t.unmapped as usize);
        unmapped += unknown;
        truncated |= t.truncated;
        damaged += usize::from(streams(&pdf, i).iter().any(|&n| is_cut(&pdf, n)));
        if letters + unknown < FEW_LETTERS && is_picture(&input, letters + unknown) {
            pictures += 1;
        } else if unknown > letters {
            nameless += 1;
        } else if letters > 0 {
            read += 1;
            images |= t.images > 0;
        }
        let lines = pdftext::lines(&t);
        if lines.is_empty() {
            continue;
        }
        let page = i + 1;
        let text = lines.iter().map(|l| l.text.as_str()).collect::<Vec<_>>().join("\n");
        d.c.text(&text, &|_| format!("{page}쪽"));
        if t.rotate.rem_euclid(360) == 0 {
            for (k, tb) in pdftext::tables(&t, pdftext::Mode::Auto).iter().enumerate() {
                let rows: Vec<Vec<String>> =
                    tb.rows.iter().map(|r| r.iter().map(|cell| cell.text.clone()).collect()).collect();
                let k = k + 1;
                d.c.table(&rows, &|r, col| format!("{page}쪽 표 {k} ({}행 {}열)", r + 1, col + 1));
            }
        }
    }
    let mut cut = false;
    for n in pdf.object_numbers() {
        let Some(o) = pdf.get(n) else { continue };
        if let Obj::Stream(x) = o {
            if x.get(b"Type").is_some_and(|t| pdf.resolve(t).is_name(b"Metadata")) {
                d.about(&sweep::xml(&sweep::part(&pdf.stream_decoded(n).unwrap_or_default())));
            }
            cut |= x.get(b"Subtype").is_some_and(|t| pdf.resolve(t).is_name(b"Form")) && is_cut(&pdf, n);
        }
        beside(&pdf, o, 0, &mut d);
    }
    if read == 0 && d.c.hits.is_empty() && d.r.entries.is_empty() {
        // what most of the pages are
        let lost = [(damaged, Why::Damaged), (pictures, Why::Scanned), (nameless, Why::NoText)];
        if let Some((k, why)) = lost.into_iter().filter(|x| x.0 > 0).max_by_key(|x| x.0) {
            let detail = match why {
                Why::Scanned if k == n => format!("{n}쪽 모두 그림"),
                Why::Scanned => format!("{n}쪽 가운데 {k}쪽이 그림"),
                _ => String::new(),
            };
            return FileReport { notes: note, chars: d.c.chars, ..FileReport::unread("pdf", why, &detail) };
        }
        if !cut {
            d.r.notes.push(String::from("글자가 없는 PDF예요"));
        }
    }
    d.r.notes.splice(0..0, note);
    if pictures > 0 {
        d.lacks(&format!("{n}쪽 가운데 {pictures}쪽은 글자가 없는 그림(스캔)이라 읽지 못했어요"));
    }
    if unmapped > 0 {
        d.lacks(&format!("글꼴에 글자 정보가 없어 읽지 못한 글자가 {unmapped}개 있어요"));
    }
    if damaged > 0 || cut {
        d.lacks("손상되어 다 읽지 못한 쪽이 있어요");
    }
    if pdf.recovered() && !bytes[bytes.len().saturating_sub(1024)..].windows(5).any(|w| w == b"%%EOF") {
        d.lacks("파일이 잘려 있어 남은 쪽만 읽었어요");
    }
    if truncated {
        d.lacks("너무 복잡한 쪽이 있어 일부만 읽었어요");
    }
    if images {
        d.r.notes.push(String::from("그림 속 글자는 읽지 않았어요"));
    }
    d.done()
}

/// Whether a page with next to no letters is a picture: a scan, or letters turned into shapes.
fn is_picture(page: &PageInput, letters: usize) -> bool {
    let t = pdftext::page(page, &pdftext::Options { paint_log: true, ..pdftext::Options::default() });
    let [x0, y0, x1, y1] = t.media_box;
    // half an inch at most: rules and boxes are longer, the strokes of a letter are not
    let short = |w: f32, h: f32| usize::from(w.abs().max(h.abs()) < 36.0);
    let (mut images, mut covered, mut shapes, mut strokes) = (0, 0.0, 0, 0);
    for s in t.segments.iter().filter(|s| s.stroke) {
        let (w, h) = (s.x1 - s.x0, s.y1 - s.y0);
        shapes += usize::from(w.abs() > 0.5 && h.abs() > 0.5);
        strokes += short(w, h);
    }
    for op in &t.paint {
        match op {
            PaintOp::Image { bbox: b, .. } => {
                images += 1;
                covered += (b.x1.min(x1) - b.x0.max(x0)).max(0.0) * (b.y1.min(y1) - b.y0.max(y0)).max(0.0);
            }
            PaintOp::Fill { bbox: b, rect, .. } => {
                shapes += usize::from(!rect);
                strokes += short(b.x1 - b.x0, b.y1 - b.y0);
            }
            PaintOp::Glyph { .. } => {}
        }
    }
    // a registration number has that many digits
    let many = 13;
    let drawn = images + shapes > 0 || strokes >= many;
    covered * 2.0 >= (x1 - x0) * (y1 - y0) || shapes >= many || (letters == 0 && drawn)
}

/// The streams page `i` is drawn with.
fn streams(pdf: &pdfpages::Doc, i: usize) -> Vec<u32> {
    let all = |a: &[Obj]| a.iter().filter_map(|x| x.as_ref().map(|r| r.0)).collect();
    match pdf.page_dict(i).get(b"Contents") {
        Some(Obj::Ref(n, _)) => match pdf.get(*n) {
            Some(Obj::Array(a)) => all(a),
            _ => vec![*n],
        },
        Some(Obj::Array(a)) => all(a),
        _ => Vec::new(),
    }
}

/// Whether some of the data of stream `n` is missing or does not unpack.
fn is_cut(pdf: &pdfpages::Doc, n: u32) -> bool {
    let Some(raw) = pdf.stream_raw(n) else { return !matches!(pdf.get(n), Some(Obj::Null)) };
    let mut data = Cow::Borrowed(raw);
    for f in pdf.stream_filters(n) {
        let (out, stopped) = match Filter::from_name(&f) {
            Filter::Flate => filters::inflate(&data, pdfpages::MAX_DECODED),
            Filter::Ascii85 => filters::ascii85(&data, pdfpages::MAX_DECODED),
            Filter::AsciiHex => filters::ascii_hex(&data, pdfpages::MAX_DECODED),
            Filter::RunLength => filters::run_length(&data, pdfpages::MAX_DECODED),
            _ => return pdf.stream_decoded(n).is_err(),
        };
        if stopped.is_some() {
            return true;
        }
        data = Cow::Owned(out);
    }
    false
}

// ---- beside the pages

/// A text of the file: UTF-16 or UTF-8 with its mark, else in the encoding that fits (old
/// Korean programs write CP949).
fn string(b: &[u8]) -> String {
    hanenc::detect::decode_auto(b).1.text.replace('\u{feff}', "")
}

/// What stands behind the references of `o`, without a copy (a field may have ten thousand
/// others beside it).
fn look<'a>(pdf: &'a pdfpages::Doc, mut o: &'a Obj) -> &'a Obj {
    for _ in 0..DEPTH {
        let Obj::Ref(n, _) = o else { break };
        o = pdf.get(*n).unwrap_or(&Obj::Null);
    }
    o
}

/// Takes what `o` holds: a note, a field of a form, a title, a description, an attached file.
fn beside(pdf: &pdfpages::Doc, o: &Obj, depth: usize, d: &mut Reading) {
    let x = match o {
        Obj::Dict(x) | Obj::Stream(x) => x,
        Obj::Array(a) if depth < DEPTH => return a.iter().for_each(|o| beside(pdf, o, depth + 1, d)),
        _ => return,
    };
    let text = |k: &[u8]| {
        let t = match look(pdf, x.get(k)?) {
            Obj::Str(s) => string(s),
            // the choices of a list
            Obj::Array(a) => a.iter().filter_map(|o| look(pdf, o).as_str()).map(string).collect::<Vec<_>>().join("\n"),
            Obj::Stream(_) if k == b"V" => string(&stream(pdf, x.get(k))?),
            _ => return None,
        };
        Some(t).filter(|t| !t.trim().is_empty())
    };
    for k in [&b"Title"[..], b"Subject", b"Author", b"Keywords", b"Alt", b"ActualText"] {
        if let Some(t) = text(k) {
            d.about(&t);
        }
    }
    // the bytes of a signature are no note
    let note = text(b"Contents").filter(|_| !x.contains_key(b"ByteRange"));
    if let Some(t) = &note {
        d.beside(t, "메모");
    }
    if let Some(v) = text(b"V") {
        d.c.table(&[vec![label(pdf, x), v]], &|_, _| String::from("입력란"));
    } else if let (None, Some(looks)) = (&note, x.get(b"AP").and_then(|a| dict(pdf, a)?.get(b"N").cloned())) {
        d.beside(&drawn(pdf, looks), "메모");
    }
    if let Some(files) = x.get(b"EF").and_then(|e| dict(pdf, e)) {
        let name = text(b"UF").or_else(|| text(b"F")).unwrap_or_else(|| String::from("첨부 파일"));
        match files.iter().find_map(|(_, f)| stream(pdf, Some(f))) {
            Some(b) => d.embed(&name, &b),
            None => d.r.entries.push((name, FileReport::unread("other", Why::Damaged, ""))),
        }
    }
    if let Some(f) = x.get(b"XFA") {
        let parts = if let Obj::Array(a) = pdf.resolve(f) { a } else { vec![f.clone()] };
        for b in parts.iter().filter_map(|p| stream(pdf, Some(p))) {
            d.beside(&sweep::xml(&sweep::part(&b)), "입력란");
        }
    }
    if depth < DEPTH {
        x.iter().for_each(|(_, o)| beside(pdf, o, depth + 1, d));
    }
}

/// What the field of a form is called, by its own name or that of the field it is a part of.
fn label(pdf: &pdfpages::Doc, field: &Dict) -> String {
    let mut names = Vec::new();
    let mut x = field;
    for _ in 0..DEPTH {
        names.extend([&b"T"[..], b"TU"].iter().filter_map(|k| look(pdf, x.get(k)?).as_str().map(string)));
        let Some(parent) = x.get(b"Parent").and_then(|p| look(pdf, p).as_dict()) else { break };
        x = parent;
    }
    let told = names.iter().position(|n| kpii::header_kind(n).is_some()).unwrap_or(0);
    names.into_iter().nth(told).unwrap_or_default()
}

/// The text of a stamp, or of a note that only has its looks.
fn drawn(pdf: &pdfpages::Doc, looks: Obj) -> String {
    let (mut forms, mut r) = (Dict::new(), Dict::new());
    forms.insert(b"N", looks);
    r.insert(b"XObject", Obj::Dict(forms));
    let page = PageInput {
        media_box: [0.0, 0.0, 612.0, 792.0],
        rotate: 0,
        content: b"/N Do".to_vec(),
        resources: resources(pdf, &Obj::Dict(r), 0, &[]),
    };
    let t = pdftext::page(&page, &pdftext::Options::default());
    pdftext::lines(&t).iter().map(|l| l.text.as_str()).collect::<Vec<_>>().join("\n")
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
