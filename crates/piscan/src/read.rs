//! Format detection and the readers: every format becomes text and tables for
//! the [`Collector`](crate::Collector).

use std::collections::BTreeMap;

use crate::{Collector, FileReport, Lines, Settings, Why, cell_name};
use zipkit::read::{Archive, Entry};

/// Larger files are not read.
pub(crate) const MAX_FILE: usize = 512 << 20;
/// Largest member of a ZIP (or part of an Office file) unpacked.
const MAX_PART: usize = 256 << 20;
/// Most bytes unpacked from one archive, nested archives included.
const MAX_ARCHIVE: usize = 1 << 30;
/// Archives inside archives are opened this deep.
const MAX_DEPTH: u8 = 2;

fn contains(hay: &[u8], needle: &[u8]) -> bool {
    hay.len() >= needle.len() && hay.windows(needle.len()).any(|w| w == needle)
}

fn ext(name: &str) -> String {
    let base = name.rsplit(['/', '\\']).next().unwrap_or(name);
    match base.rfind('.') {
        Some(i) if i > 0 => base[i + 1..].to_ascii_lowercase(),
        _ => String::new(),
    }
}

/// The format id a name suggests, for files that are not read.
fn by_name(name: &str) -> &'static str {
    match ext(name).as_str() {
        "xlsx" | "xlsm" | "xltx" => "xlsx",
        "xls" | "xlt" => "xls",
        "csv" | "tsv" => "csv",
        "docx" | "docm" | "dotx" => "docx",
        "doc" | "dot" => "doc",
        "hwpx" => "hwpx",
        "hwp" => "hwp",
        "odt" => "odt",
        "pdf" => "pdf",
        "pptx" => "pptx",
        "ppt" => "ppt",
        "zip" => "zip",
        "txt" | "text" | "log" => "txt",
        _ => "other",
    }
}

/// Reads one file (`depth`: how many archives it is inside).
pub(crate) fn file(name: &str, bytes: &[u8], s: &Settings, depth: u8) -> FileReport {
    if bytes.len() > MAX_FILE {
        return FileReport::unread(by_name(name), Why::TooBig, "");
    }
    if bytes.is_empty() {
        let mut r = FileReport::new(by_name(name));
        r.notes.push(String::from("빈 파일이에요"));
        return r;
    }
    let head = &bytes[..bytes.len().min(16)];
    if head.starts_with(b"PK\x03\x04") || head.starts_with(b"PK\x05\x06") {
        return zip(name, bytes, s, depth);
    }
    if cfbkit::is_cfb(bytes) {
        return cfb(name, bytes, s, depth);
    }
    if contains(&bytes[..bytes.len().min(1024)], b"%PDF-") {
        return crate::pdf::read(bytes, s);
    }
    if bytes.starts_with(b"HWP Document File") {
        return FileReport::unread("hwp", Why::OldHwp, "HWP 3.0");
    }
    if let Some(what) = other_archive(head) {
        return FileReport::unread("archive", Why::Archive, what);
    }
    if is_image(bytes) {
        return FileReport::unread("image", Why::Image, "");
    }
    let e = ext(name);
    let legacy = xlslegacy::detect(bytes);
    if legacy == xlslegacy::Kind::Biff
        || legacy == xlslegacy::Kind::Xml2003
        || (matches!(e.as_str(), "xls" | "xlt") && legacy == xlslegacy::Kind::Html)
    {
        return xls(bytes, s);
    }
    text(name, bytes, s)
}

fn other_archive(head: &[u8]) -> Option<&'static str> {
    if head.starts_with(b"Rar!\x1a\x07") {
        Some("rar")
    } else if head.starts_with(b"7z\xBC\xAF\x27\x1C") {
        Some("7z")
    } else if head.starts_with(b"ALZ\x01") {
        Some("alz")
    } else if head.starts_with(b"EGGA") {
        Some("egg")
    } else if head.starts_with(b"\x1F\x8B") {
        Some("gz")
    } else {
        None
    }
}

fn is_image(b: &[u8]) -> bool {
    b.starts_with(b"\x89PNG\r\n\x1a\n")
        || b.starts_with(b"\xFF\xD8\xFF")
        || b.starts_with(b"GIF87a")
        || b.starts_with(b"GIF89a")
        || (b.starts_with(b"BM") && b.len() >= 26 && b[6..10] == [0, 0, 0, 0])
        || (b.starts_with(b"RIFF") && b.get(8..12) == Some(b"WEBP"))
        || b.starts_with(b"II*\0")
        || b.starts_with(b"MM\0*")
        || (b.get(4..8) == Some(b"ftyp")
            && b.get(8..12)
                .is_some_and(|x| matches!(x, b"heic" | b"heix" | b"mif1" | b"avif" | b"heim" | b"heis" | b"msf1")))
}

// ---- text files

/// A document that decodes to text: CSV and TSV as tables, anything else as lines.
fn text(name: &str, bytes: &[u8], s: &Settings) -> FileReport {
    let window = &bytes[..bytes.len().min(4096)];
    let utf16_shape = window.starts_with(b"\xFF\xFE")
        || window.starts_with(b"\xFE\xFF")
        || (window.len() >= 8
            && (window.iter().step_by(2).all(|&b| b == 0) || window.iter().skip(1).step_by(2).all(|&b| b == 0)));
    if window.contains(&0) && !utf16_shape {
        return FileReport::unread("other", Why::NotDocument, "");
    }
    let (det, dec) = hanenc::detect::decode_auto(bytes);
    let (encoding, dec) = match det.alternative {
        // the bytes of full-width digits by themselves also spell rare hangul
        Some(hanenc::Encoding::Utf8) if det.encoding == hanenc::Encoding::Cp949 => {
            let u = hanenc::decode_as(bytes, hanenc::Encoding::Utf8);
            let digits = u.errors == 0 && u.text.contains(|c| matches!(c, '０'..='９'));
            if digits { (hanenc::Encoding::Utf8, u) } else { (det.encoding, dec) }
        }
        _ => (det.encoding, dec),
    };
    let utf16 = matches!(encoding, hanenc::Encoding::Utf16Le | hanenc::Encoding::Utf16Be);
    if !utf16 && bytes.contains(&0) {
        return FileReport::unread("other", Why::NotDocument, "");
    }
    let chars = dec.text.chars().count().max(1);
    let controls = dec.text.chars().filter(|c| c.is_control() && !matches!(c, '\n' | '\r' | '\t' | '\u{c}')).count();
    if dec.errors * 20 > chars || (controls >= 16 && controls * 20 > chars) {
        return FileReport::unread("other", Why::NotDocument, "");
    }
    let t = dec.text.strip_prefix('\u{feff}').unwrap_or(&dec.text);
    let e = ext(name);
    let first = t.lines().find(|l| !l.trim().is_empty()).unwrap_or("");
    // JSON and markup have commas and such words in their first line too
    let header_row = (first.contains('\t') || first.contains(','))
        && !first.trim_start().starts_with(['{', '[', '<'])
        && first.split(['\t', ',']).any(|c| kpii::header_kind(c.trim().trim_matches('"')).is_some());
    let table = matches!(e.as_str(), "csv" | "tsv") || header_row;
    let mut r = FileReport::new(if table { "csv" } else { "txt" });
    if !matches!(encoding, hanenc::Encoding::Ascii | hanenc::Encoding::Utf8) {
        r.notes.push(format!("{} 글자 형식으로 읽었어요", encoding.name()));
    }
    let mut c = Collector::new(s);
    if table {
        let rows = csv_rows(t);
        c.table(&rows, &|row, col| cell_name(row, col));
    } else {
        let lines = Lines::new(t);
        c.text(t, &|at| format!("{}번째 줄", lines.of(at)));
    }
    r.hits = c.hits;
    r.chars = c.chars;
    r
}

/// CSV or TSV text as rows of cells (RFC 4180 quotes; the delimiter is guessed).
pub(crate) fn csv_rows(text: &str) -> Vec<Vec<String>> {
    let (_, cells) = kpii::cells(text);
    let mut rows: Vec<Vec<String>> = Vec::new();
    for c in cells {
        while rows.len() <= c.row {
            rows.push(Vec::new());
        }
        let row = &mut rows[c.row];
        while row.len() < c.col {
            row.push(String::new());
        }
        row.push(text[c.start..c.end].replace("\"\"", "\""));
    }
    rows
}

// ---- spreadsheets

/// The text a number cell holds for finding: what Excel shows when that is the number's own
/// digits (`010203-4123453` through the format `000000-0000000`), else its digits, as the
/// display may have lost some (`9.00101E+12`) or have commas between them.
fn sheet_cell(display: &str, v: f64, raw: &str) -> String {
    let shown: String = display.chars().filter(char::is_ascii_digit).collect();
    match crate::whole(v) {
        Some(n) if shown.trim_start_matches('0') != n || display.contains(',') => n,
        None if shown != raw.chars().filter(char::is_ascii_digit).collect::<String>() => raw.to_string(),
        _ => display.to_string(),
    }
}

struct Sheet {
    name: String,
    hidden: bool,
    rows: Vec<Vec<String>>,
}

fn sheets_to_report(format: &'static str, sheets: Vec<Sheet>, errors: usize, s: &Settings) -> FileReport {
    let mut r = FileReport::new(format);
    let mut c = Collector::new(s);
    for sh in &sheets {
        let before = c.hits.len();
        let label = if sh.hidden { format!("{} (숨긴 시트)", sh.name) } else { sh.name.clone() };
        c.table(&sh.rows, &|row, col| format!("{label} {}", cell_name(row, col)));
        if sh.hidden && c.hits.len() > before {
            r.notes.push(format!("숨긴 시트 '{}'에 개인정보가 있어요", sh.name));
        }
    }
    if errors > 0 {
        r.partial = true;
        r.notes.push(format!("시트 {errors}개는 읽지 못했어요"));
    }
    r.hits = c.hits;
    r.chars = c.chars;
    r
}

fn xlsx(parts: &[(String, Vec<u8>)], s: &Settings) -> FileReport {
    let by_part: BTreeMap<&str, &[u8]> = parts.iter().rev().map(|(k, v)| (k.as_str(), v.as_slice())).collect();
    let get = |n: &str| by_part.get(n).copied();
    let wb = match xlsxread::Workbook::open(&get) {
        Ok(w) => w,
        Err(e) => return FileReport::unread("xlsx", Why::Damaged, &e.to_string()),
    };
    let mut sheets = Vec::new();
    let mut errors = 0;
    for si in wb.sheets() {
        match wb.read(si.index) {
            Ok(t) => {
                let rows = t
                    .rows
                    .iter()
                    .map(|row| {
                        row.iter()
                            .map(|c| match &c.value {
                                xlsxread::Value::Num(v, raw) => sheet_cell(&c.display, *v, raw),
                                xlsxread::Value::Str(t) => t.clone(),
                                _ => c.display.clone(),
                            })
                            .collect()
                    })
                    .collect();
                let hidden = si.state != xlsxread::SheetState::Visible;
                sheets.push(Sheet { name: si.name.clone(), hidden, rows });
            }
            Err(_) => errors += 1,
        }
    }
    sheets_to_report("xlsx", sheets, errors, s)
}

fn xls(bytes: &[u8], s: &Settings) -> FileReport {
    let wb = match xlslegacy::open(bytes) {
        Ok(w) => w,
        Err(xlslegacy::Error::Encrypted(m)) => {
            return if s.password.is_some() {
                FileReport::unread("xls", Why::Unsupported, &format!("옛 엑셀(.xls) 암호({m})는 풀지 못해요"))
            } else {
                FileReport::unread("xls", Why::Locked, m)
            };
        }
        Err(xlslegacy::Error::Limit(m)) => return FileReport::unread("xls", Why::TooBig, m),
        Err(xlslegacy::Error::Unsupported(m)) => return FileReport::unread("xls", Why::Unsupported, &m),
        Err(e) => return FileReport::unread("xls", Why::Damaged, &e.to_string()),
    };
    let mut sheets = Vec::new();
    let mut errors = 0;
    for si in wb.sheets() {
        match wb.read(si.index) {
            Ok(t) => {
                let rows = t
                    .rows
                    .iter()
                    .map(|row| {
                        row.iter()
                            .map(|c| match &c.value {
                                xlslegacy::Value::Num(v, raw) => sheet_cell(&c.display, *v, raw),
                                xlslegacy::Value::Str(t) => t.clone(),
                                _ => c.display.clone(),
                            })
                            .collect()
                    })
                    .collect();
                let hidden = si.state != xlslegacy::SheetState::Visible;
                sheets.push(Sheet { name: si.name.clone(), hidden, rows });
            }
            Err(_) => errors += 1,
        }
    }
    sheets_to_report("xls", sheets, errors, s)
}

// ---- word processors

fn note_label(kind: doctext::NoteKind) -> &'static str {
    match kind {
        doctext::NoteKind::Footnote => "각주",
        doctext::NoteKind::Endnote => "미주",
        doctext::NoteKind::Header => "머리말",
        doctext::NoteKind::Footer => "꼬리말",
    }
}

struct Walk<'a> {
    c: &'a mut Collector,
    para: usize,
    table: usize,
}

impl Walk<'_> {
    fn para(&mut self, text: &str, within: Option<&str>) {
        self.para += 1;
        let place = match within {
            Some(w) => w.to_string(),
            None => format!("{}번째 문단", self.para),
        };
        self.c.text(text, &|_| place.clone());
    }

    fn table(&mut self, rows: &[Vec<String>], within: Option<&str>) {
        self.table += 1;
        let k = self.table;
        let pre = within.map_or(String::new(), |w| format!("{w} "));
        self.c.table(rows, &|r, col| format!("{pre}표 {k} ({}행 {}열)", r + 1, col + 1));
    }

    fn doc(&mut self, blocks: &[doctext::Block], within: Option<&str>) {
        for b in blocks {
            match b {
                doctext::Block::Para(p) => self.para(&p.text, within),
                doctext::Block::Table(t) => self.table(&t.rows, within),
                doctext::Block::Note(n) => self.doc(&n.blocks, Some(note_label(n.kind))),
            }
        }
    }

    fn hwp(&mut self, blocks: &[hwp5read::Block], within: Option<&str>) {
        for b in blocks {
            match b {
                hwp5read::Block::Para(p) => self.para(&p.text, within),
                hwp5read::Block::Table(t) => {
                    self.hwp(&t.caption, within);
                    self.table(&t.rows, within);
                }
                hwp5read::Block::Note(n) => {
                    let label = match n.kind {
                        hwp5read::NoteKind::Footnote => "각주",
                        hwp5read::NoteKind::Endnote => "미주",
                    };
                    self.hwp(&n.blocks, Some(label));
                }
                hwp5read::Block::HeaderFooter(h) => {
                    let label = match h.kind {
                        hwp5read::MarginKind::Header => "머리말",
                        hwp5read::MarginKind::Footer => "꼬리말",
                    };
                    self.hwp(&h.blocks, Some(label));
                }
                hwp5read::Block::Image(_) => {}
            }
        }
    }
}

fn word(kind: doctext::Kind, parts: &[(String, Vec<u8>)], s: &Settings) -> FileReport {
    let format = kind.name();
    let p: doctext::Parts = parts.iter().map(|(n, d)| (n.as_str(), d.as_slice())).collect();
    // Tracked deletions are still in the file: read them too.
    let opts = doctext::Options { revisions: doctext::Revisions::Show, ..doctext::Options::default() };
    let doc = match doctext::extract_with(&p, kind, &opts) {
        Ok(d) => d,
        Err(e) => return FileReport::unread(format, Why::Damaged, &e.to_string()),
    };
    let mut r = FileReport::new(format);
    let mut c = Collector::new(s);
    Walk { c: &mut c, para: 0, table: 0 }.doc(&doc.blocks, None);
    if doc.has_revisions {
        r.notes.push(String::from("변경 내용 추적으로 지운 글자도 파일에 남아 있어 함께 살폈어요"));
    }
    // Hangul keeps the start of the text for file previews (탐색기 미리보기).
    if kind == doctext::Kind::Hwpx {
        if let Some((_, d)) = parts.iter().find(|(n, _)| n.eq_ignore_ascii_case("Preview/PrvText.txt")) {
            let t = String::from_utf8_lossy(d);
            c.text(&t, &|_| String::from("미리보기 글자"));
        }
    }
    r.hits = c.hits;
    r.chars = c.chars;
    r
}

fn hwp(bytes: &[u8], cfb: &cfbkit::Cfb, paths: &[String], s: &Settings) -> FileReport {
    let d = match hwp5read::open_bytes(bytes) {
        Ok(d) => d,
        Err(hwp5read::Error::Encrypted) => return FileReport::unread("hwp", Why::Locked, "HWP"),
        Err(e @ (hwp5read::Error::Distribution | hwp5read::Error::Drm)) => {
            return FileReport::unread("hwp", Why::Protected, &e.message());
        }
        Err(hwp5read::Error::TooLarge) => return FileReport::unread("hwp", Why::TooBig, ""),
        Err(e) => return FileReport::unread("hwp", Why::Damaged, &e.message()),
    };
    let mut r = FileReport::new("hwp");
    let mut c = Collector::new(s);
    Walk { c: &mut c, para: 0, table: 0 }.hwp(&d.blocks, None);
    if let Some(i) = paths.iter().position(|p| p.eq_ignore_ascii_case("PrvText")) {
        if let Ok(b) = cfb.read_entry(i) {
            let u: Vec<u16> = b.chunks_exact(2).map(|x| u16::from_le_bytes([x[0], x[1]])).collect();
            let t = String::from_utf16_lossy(&u);
            c.text(&t, &|_| String::from("미리보기 글자"));
        }
    }
    r.hits = c.hits;
    r.chars = c.chars;
    r
}

// ---- PowerPoint

/// The text runs (`<a:t>`) of a DrawingML part, a paragraph (`</a:p>`) per line.
fn drawing_text(xml: &[u8]) -> String {
    let s = String::from_utf8_lossy(xml);
    let mut out = String::new();
    let mut rest: &str = &s;
    loop {
        let t = match (rest.find("<a:t>"), rest.find("<a:t ")) {
            (Some(a), Some(b)) => Some(a.min(b)),
            (a, b) => a.or(b),
        };
        let p = rest.find("</a:p>");
        match (t, p) {
            (Some(ti), pi) if pi.is_none_or(|pi| ti < pi) => {
                let after = &rest[ti..];
                let Some(open_end) = after.find('>') else { break };
                let body = &after[open_end + 1..];
                let Some(close) = body.find("</a:t>") else { break };
                unescape_into(&body[..close], &mut out);
                rest = &body[close + 6..];
            }
            (_, Some(pi)) => {
                out.push('\n');
                rest = &rest[pi + 6..];
            }
            _ => break,
        }
    }
    out
}

fn unescape_into(s: &str, out: &mut String) {
    let mut rest = s;
    while let Some(i) = rest.find('&') {
        out.push_str(&rest[..i]);
        let tail = &rest[i..];
        let Some(j) = tail.find(';').filter(|&j| j <= 10) else {
            out.push('&');
            rest = &tail[1..];
            continue;
        };
        let ent = &tail[1..j];
        let ch = match ent {
            "amp" => Some('&'),
            "lt" => Some('<'),
            "gt" => Some('>'),
            "quot" => Some('"'),
            "apos" => Some('\''),
            _ => ent
                .strip_prefix("#x")
                .or_else(|| ent.strip_prefix("#X"))
                .and_then(|h| u32::from_str_radix(h, 16).ok())
                .or_else(|| ent.strip_prefix('#').and_then(|d| d.parse().ok()))
                .and_then(char::from_u32),
        };
        match ch {
            Some(c) => {
                out.push(c);
                rest = &tail[j + 1..];
            }
            None => {
                out.push('&');
                rest = &tail[1..];
            }
        }
    }
    out.push_str(rest);
}

fn slide_number(name: &str, prefix: &str) -> Option<usize> {
    name.strip_prefix(prefix)?.strip_suffix(".xml")?.parse().ok()
}

fn pptx(parts: &[(String, Vec<u8>)], s: &Settings) -> FileReport {
    let mut r = FileReport::new("pptx");
    let mut c = Collector::new(s);
    for (prefix, label) in [("ppt/slides/slide", "슬라이드"), ("ppt/notesSlides/notesSlide", "슬라이드 노트")]
    {
        let mut slides: Vec<(usize, &Vec<u8>)> =
            parts.iter().filter_map(|(n, d)| slide_number(n, prefix).map(|k| (k, d))).collect();
        slides.sort_by_key(|x| x.0);
        for (k, d) in slides {
            let t = drawing_text(d);
            c.text(&t, &|_| format!("{label} {k}"));
        }
    }
    r.hits = c.hits;
    r.chars = c.chars;
    r
}

// ---- ZIP: Office packages and archives

fn entry_name(e: &Entry) -> String {
    let raw = e.unicode_path().unwrap_or(&e.name);
    let s = if e.utf8_flag() || e.unicode_path().is_some() {
        String::from_utf8_lossy(raw).into_owned()
    } else {
        match std::str::from_utf8(raw) {
            Ok(s) => s.to_string(),
            Err(_) => hanenc::decode_as(raw, hanenc::Encoding::Cp949).text,
        }
    };
    s.replace('\\', "/").trim_start_matches('/').to_string()
}

/// The XML parts (and a few text ones) of an Office package.
fn package_parts(ar: &Archive, bytes: &[u8], names: &[String]) -> Result<Vec<(String, Vec<u8>)>, (Why, String)> {
    let wanted = |n: &str| {
        let l = n.to_ascii_lowercase();
        l.ends_with(".xml")
            || l.ends_with(".rels")
            || l.ends_with(".hpf")
            || l == "mimetype"
            || l == "preview/prvtext.txt"
    };
    let mut out = Vec::new();
    let mut total = 0usize;
    for (i, e) in ar.entries.iter().enumerate() {
        if e.is_dir() || !wanted(&names[i]) {
            continue;
        }
        if e.is_encrypted() {
            return Err((Why::Locked, String::from("encrypted part")));
        }
        let d = ar.extract(bytes, e, MAX_PART).map_err(|err| match err {
            zipkit::Error::Limit(m) => (Why::TooBig, m.to_string()),
            err => (Why::Damaged, err.to_string()),
        })?;
        total += d.len();
        if total > MAX_PART {
            return Err((Why::TooBig, String::new()));
        }
        out.push((names[i].clone(), d));
    }
    Ok(out)
}

fn zip(name: &str, bytes: &[u8], s: &Settings, depth: u8) -> FileReport {
    let ar = match Archive::open(bytes) {
        Ok(a) => a,
        Err(e) => {
            let f = by_name(name);
            return FileReport::unread(if f == "other" { "zip" } else { f }, Why::Damaged, &e.to_string());
        }
    };
    let names: Vec<String> = ar.entries.iter().map(entry_name).collect();
    let has = |n: &str| names.iter().any(|x| x.eq_ignore_ascii_case(n));
    let mimetype = names
        .iter()
        .position(|x| x == "mimetype")
        .and_then(|i| ar.extract(bytes, &ar.entries[i], 1024).ok())
        .map(|m| String::from_utf8_lossy(&m).trim().to_string())
        .unwrap_or_default();
    let office: Option<&'static str> = if has("xl/workbook.xml") {
        Some("xlsx")
    } else if has("word/document.xml") {
        Some("docx")
    } else if mimetype == "application/hwp+zip" || has("Contents/section0.xml") || has("Contents/content.hpf") {
        Some("hwpx")
    } else if mimetype.starts_with("application/vnd.oasis.opendocument.text") {
        Some("odt")
    } else if has("ppt/presentation.xml") {
        Some("pptx")
    } else if mimetype.starts_with("application/vnd.oasis.opendocument") {
        return FileReport::unread("other", Why::Unsupported, &mimetype);
    } else {
        None
    };
    if let Some(kind) = office {
        let parts = match package_parts(&ar, bytes, &names) {
            Ok(p) => p,
            Err((why, d)) => return FileReport::unread(kind, why, &d),
        };
        return match kind {
            "xlsx" => xlsx(&parts, s),
            "docx" => word(doctext::Kind::Docx, &parts, s),
            "hwpx" => word(doctext::Kind::Hwpx, &parts, s),
            "odt" => word(doctext::Kind::Odt, &parts, s),
            _ => pptx(&parts, s),
        };
    }
    archive(&ar, bytes, &names, s, depth)
}

/// Opens an encrypted member with the password the user gave.
fn decrypt_entry(ar: &Archive, bytes: &[u8], e: &Entry, pw: &str) -> Result<Vec<u8>, (Why, String)> {
    let raw = ar.raw(bytes, e).map_err(|x| (Why::Damaged, x.to_string()))?;
    let inflate = |method: u16, d: Vec<u8>| -> Result<Vec<u8>, (Why, String)> {
        match method {
            0 => Ok(d),
            8 => zipkit::inflate::inflate(&d, MAX_PART).map_err(|x| (Why::Damaged, format!("{x:?}"))),
            m => Err((Why::Unsupported, format!("compression method {m}"))),
        }
    };
    let aes =
        lockkit::zipaes::parse_extra(&e.local_extra).is_some() || lockkit::zipaes::parse_extra(&e.extra).is_some();
    if aes {
        let extra = if lockkit::zipaes::parse_extra(&e.local_extra).is_some() { &e.local_extra } else { &e.extra };
        let (method, d) = lockkit::zipaes::decrypt(&raw, extra, pw.as_bytes()).map_err(|x| match x {
            lockkit::Error::WrongPassword | lockkit::Error::Integrity => (Why::WrongPassword, String::new()),
            x => (Why::Damaged, x.to_string()),
        })?;
        inflate(method, d)
    } else {
        let check = if e.flags & 8 != 0 { (e.dos_time >> 8) as u8 } else { (e.crc32 >> 24) as u8 };
        let d = lockkit::zipaes::zipcrypto_decrypt(&raw, check, pw.as_bytes()).map_err(|x| match x {
            lockkit::Error::WrongPassword => (Why::WrongPassword, String::new()),
            x => (Why::Damaged, x.to_string()),
        })?;
        let d = inflate(e.method, d).map_err(|_| (Why::WrongPassword, String::new()))?;
        if zipkit::crc32::crc32(&d) != e.crc32 {
            return Err((Why::WrongPassword, String::new()));
        }
        Ok(d)
    }
}

fn archive(ar: &Archive, bytes: &[u8], names: &[String], s: &Settings, depth: u8) -> FileReport {
    let mut r = FileReport::new("zip");
    if depth >= MAX_DEPTH {
        return FileReport::unread("zip", Why::Unsupported, "압축 파일 안의 압축 파일은 두 겹까지만 열어요");
    }
    let mut total = 0usize;
    for (i, e) in ar.entries.iter().enumerate() {
        if e.is_dir() {
            continue;
        }
        let n = &names[i];
        let data = if e.is_encrypted() {
            match &s.password {
                None => Err((Why::Locked, String::new())),
                Some(pw) => decrypt_entry(ar, bytes, e, pw),
            }
        } else if e.uncompressed_size > MAX_PART as u64 {
            Err((Why::TooBig, String::new()))
        } else {
            ar.extract(bytes, e, MAX_PART).map_err(|x| match x {
                zipkit::Error::Limit(m) => (Why::TooBig, m.to_string()),
                x => (Why::Damaged, x.to_string()),
            })
        };
        let rep = match data {
            Ok(d) => {
                total += d.len();
                if total > MAX_ARCHIVE {
                    r.partial = true;
                    r.notes.push(String::from("압축을 풀면 너무 커서 일부만 살폈어요"));
                    break;
                }
                let mut x = file(n, &d, s, depth + 1);
                if e.is_encrypted() {
                    x.notes.insert(0, String::from("암호를 넣어 열었어요"));
                }
                x
            }
            Err((why, d)) => FileReport::unread(by_name(n), why, &d),
        };
        r.entries.push((n.clone(), rep));
    }
    r
}

// ---- compound files: old Office, Hangul, encrypted OOXML

fn cfb(name: &str, bytes: &[u8], s: &Settings, depth: u8) -> FileReport {
    let c = match cfbkit::Cfb::open(bytes) {
        Ok(c) => c,
        Err(e) => {
            let f = by_name(name);
            return FileReport::unread(if f == "other" { "doc" } else { f }, Why::Damaged, &e.to_string());
        }
    };
    let paths: Vec<String> = (0..c.entries().len()).map(|i| c.path(i)).collect();
    let find = |p: &str| paths.iter().position(|x| x.eq_ignore_ascii_case(p));
    if let (Some(ii), Some(pi)) = (find("EncryptionInfo"), find("EncryptedPackage")) {
        let f = match by_name(name) {
            f @ ("xlsx" | "docx" | "pptx") => f,
            _ => "xlsx",
        };
        let Some(pw) = &s.password else { return FileReport::unread(f, Why::Locked, "") };
        let (Ok(info), Ok(pkg)) = (c.read_entry(ii), c.read_entry(pi)) else {
            return FileReport::unread(f, Why::Damaged, "");
        };
        return match lockkit::office::decrypt(&info, &pkg, pw) {
            Ok(z) => {
                let mut r = file(name, &z, s, depth);
                r.notes.insert(0, String::from("암호를 넣어 열었어요"));
                r
            }
            Err(lockkit::Error::WrongPassword) => FileReport::unread(f, Why::WrongPassword, ""),
            Err(lockkit::Error::Unsupported(m)) => FileReport::unread(f, Why::Unsupported, m),
            Err(e) => FileReport::unread(f, Why::Damaged, &e.to_string()),
        };
    }
    if find("FileHeader").is_some() {
        return hwp(bytes, &c, &paths, s);
    }
    if find("Workbook").is_some() || find("Book").is_some() {
        return xls(bytes, s);
    }
    if find("WordDocument").is_some() {
        return FileReport::unread("doc", Why::OldWord, "");
    }
    if find("PowerPoint Document").is_some() {
        return FileReport::unread("ppt", Why::OldPowerPoint, "");
    }
    let f = by_name(name);
    FileReport::unread(if f == "other" { "doc" } else { f }, Why::Unsupported, "compound file")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Status;

    #[test]
    fn drawing_text_lines() {
        let x = br#"<p:sld><a:p><a:r><a:t>&#xC774;&#47492; &amp;</a:t></a:r><a:r><a:t xml:space="preserve"> 900101-1234568</a:t></a:r></a:p><a:p><a:r><a:t>&lt;b&gt;</a:t></a:r></a:p></p:sld>"#;
        assert_eq!(drawing_text(x), "이름 & 900101-1234568\n<b>\n");
    }

    #[test]
    fn csv_rows_quotes() {
        assert_eq!(csv_rows("a,\"b,\"\"c\"\"\"\n1,2\n"), vec![vec!["a", "b,\"c\""], vec!["1", "2"]]);
    }

    #[test]
    fn statuses() {
        assert_eq!(Why::Image.status(), Status::Skipped);
        assert_eq!(Why::Locked.status(), Status::Unread);
    }
}
