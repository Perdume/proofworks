//! Format detection and the readers: every format becomes text and tables for
//! the [`Collector`](crate::Collector).

use std::borrow::Cow;
use std::collections::BTreeMap;

use crate::{Collector, FileReport, Lines, SKIP_IMAGE, Settings, Status, Why, cell_name, sweep};
use zipkit::read::{Archive, Entry};

/// Larger files are not read.
pub(crate) const MAX_FILE: usize = 512 << 20;
/// Largest member of a ZIP (or part of an Office file) unpacked.
const MAX_PART: usize = 256 << 20;
/// Most bytes unpacked from one archive, nested archives included.
const MAX_ARCHIVE: usize = 1 << 30;
/// Archives inside archives, and files inside documents, are opened this deep.
const MAX_DEPTH: u8 = 2;
/// Fewer letters than this beside a picture are its title, not the text of a document.
pub(crate) const FEW_LETTERS: usize = 40;

fn contains(hay: &[u8], needle: &[u8]) -> bool {
    hay.len() >= needle.len() && hay.windows(needle.len()).any(|w| w == needle)
}

fn count(hay: &[u8], needle: &[u8]) -> usize {
    hay.windows(needle.len()).filter(|w| *w == needle).count()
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

/// A document while it is read.
pub(crate) struct Reading<'a> {
    s: &'a Settings,
    /// How many files it is inside.
    depth: u8,
    pub(crate) c: Collector,
    pub(crate) r: FileReport,
    /// Pictures in it: the text in them is not read.
    pictures: usize,
    /// Characters read beside its body.
    beside: usize,
}

impl<'a> Reading<'a> {
    pub(crate) fn new(format: &'static str, s: &'a Settings, depth: u8) -> Reading<'a> {
        Reading { s, depth, c: Collector::new(s), r: FileReport::new(format), pictures: 0, beside: 0 }
    }

    /// Something in it was not read; `note` says what.
    pub(crate) fn lacks(&mut self, note: &str) {
        self.r.partial = true;
        self.r.notes.push(note.to_string());
    }

    /// Text from beside the body.
    pub(crate) fn beside(&mut self, text: &str, place: &str) {
        self.beside += text.chars().count();
        self.c.beside(text, place);
    }

    /// What its file properties say.
    pub(crate) fn about(&mut self, text: &str) {
        self.c.beside(text, "문서 정보");
    }

    /// A file that was put into it is read as a member of an archive is.
    pub(crate) fn embed(&mut self, name: &str, data: &[u8]) {
        let (name, data) = match object(data) {
            Object::File(n, d) => (n.unwrap_or_else(|| name.to_string()), d),
            Object::Chart(d) => return self.beside(&sweep::xml(&sweep::part(&d)), "차트"),
            Object::Equation => return,
        };
        let r = if self.depth < MAX_DEPTH {
            file(&name, &data, self.s, self.depth + 1)
        } else {
            FileReport::unread(by_name(&name), Why::Unsupported, "파일 안의 파일은 두 겹까지만 열어요")
        };
        self.r.entries.push((name, r));
    }

    /// The report. A document with pictures and next to no text was not read.
    pub(crate) fn done(mut self) -> FileReport {
        self.r.hits = self.c.hits;
        self.r.chars = self.c.chars;
        if self.pictures > 0 {
            let few = self.c.chars.max(self.beside) < FEW_LETTERS;
            if few && self.r.hits.is_empty() && self.r.entries.is_empty() {
                let mut r = FileReport::unread(self.r.format, Why::Scanned, &format!("그림 {}개", self.pictures));
                (r.chars, r.notes) = (self.r.chars, self.r.notes);
                return r;
            }
            self.r.partial |= few;
            self.r.notes.push(format!("그림 {}개 속 글자는 읽지 않았어요", self.pictures));
        }
        self.r
    }
}

/// Reads one file (`depth`: how many files it is inside).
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
        return crate::pdf::read(bytes, s, depth);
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
        return xls(bytes, None, s, depth);
    }
    text(name, bytes, s)
}

/// The first bytes of programs, shortcuts and icons; of sound and film; of fonts, of
/// Photoshop files, and of what macOS writes beside a file (`._명단.xlsx`).
#[rustfmt::skip]
const NOT_DOCUMENTS: [&[u8]; 28] = [
    b"MZ", b"\x7FELF", b"\xCA\xFE\xBA\xBE", b"\xCF\xFA\xED\xFE", b"\0asm", b"L\0\0\0\x01\x14\x02\0", b"\0\0\x01\0",
    b"ID3", b"\xFF\xFB", b"\xFF\xF3", b"\xFF\xF1", b"\xFF\xF9", b"OggS", b"fLaC", b"RIFF", b"MThd", b"FLV\x01",
    b"\x1A\x45\xDF\xA3", b"\x30\x26\xB2\x75\x8E\x66\xCF\x11", b"\0\0\x01\xBA", b"\0\0\x01\xB3",
    b"OTTO\0", b"ttcf\0", b"\0\x01\0\0\0", b"wOFF", b"wOF2", b"8BPS", b"\0\x05\x16\x07",
];

/// A file that is neither text nor a format with a reader: what it is, where that can be told.
fn other(name: &str, b: &[u8]) -> FileReport {
    let at = |i: usize, sig: &[u8]| b.get(i..i + sig.len()) == Some(sig);
    let head = &b[..b.len().min(64)];
    if contains(head, b"DRMONE") || contains(head, b"NASCA DRM") || at(0, b"SCDSA") {
        return FileReport::unread(by_name(name), Why::Protected, "DRM");
    }
    let packed = [
        (at(257, b"ustar"), "tar"),
        (at(0, b"BZh"), "bz2"),
        (at(0, b"\xFD7zXZ\0"), "xz"),
        (at(0, b"\x28\xB5\x2F\xFD"), "zst"),
        (at(2, b"-lh") || at(2, b"-lz"), "lzh"),
        (at(0, b"MSCF"), "cab"),
        (at(0x8001, b"CD001"), "iso"),
    ];
    if let Some((_, what)) = packed.iter().find(|p| p.0) {
        return FileReport::unread("archive", Why::Archive, what);
    }
    let database = [
        (at(0, b"SQLite format 3\0"), "SQLite 데이터베이스"),
        (at(4, b"Standard Jet DB") || at(4, b"Standard ACE DB"), "액세스 데이터베이스"),
        (at(0, b"!BDN"), "아웃룩 편지함"),
        (ext(name) == "dbf", "dBASE 데이터베이스"),
    ];
    if let Some((_, what)) = database.iter().find(|d| d.0) {
        return FileReport::unread("other", Why::Unsupported, what);
    }
    if at(4, b"ftyp") || NOT_DOCUMENTS.iter().any(|s| b.starts_with(s)) {
        return FileReport::unread("other", Why::NotDocument, "");
    }
    let f = by_name(name);
    let why = if matches!(f, "csv" | "txt" | "other") { Why::Unknown } else { Why::Damaged };
    FileReport::unread(f, why, "")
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
        return other(name, bytes);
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
        return other(name, bytes);
    }
    let chars = dec.text.chars().count().max(1);
    let controls = dec.text.chars().filter(|c| c.is_control() && !matches!(c, '\n' | '\r' | '\t' | '\u{c}')).count();
    if dec.errors * 20 > chars || (controls >= 16 && controls * 20 > chars) {
        return other(name, bytes);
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
        // tags and entities may stand inside a number
        if first.trim_start().starts_with('<') {
            c.beside(&sweep::xml(t), "본문");
        }
        let unread = if first.starts_with("{\\rtf") {
            Some("서식 있는 문서(RTF)라 일부 글자는 읽지 못했을 수 있어요. 워드에서 .docx로 저장한 뒤 다시 살펴보세요")
        } else if t.lines().any(is_packed_mail) {
            Some("메일의 첨부 파일이나 변환해 담은 본문은 읽지 못했어요. 메일 프로그램에서 열어 확인하세요")
        } else {
            None
        };
        if let Some(note) = unread {
            r.partial = true;
            r.notes.push(note.to_string());
        }
    }
    r.hits = c.hits;
    r.chars = c.chars;
    r
}

/// The line of a mail or a saved web page that says its letters are packed.
fn is_packed_mail(line: &str) -> bool {
    line.split_once(':').is_some_and(|(k, v)| {
        k.eq_ignore_ascii_case("content-transfer-encoding")
            && ["base64", "quoted-printable"].iter().any(|p| v.trim().eq_ignore_ascii_case(p))
    })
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

impl Reading<'_> {
    fn sheets(&mut self, sheets: &[Sheet], errors: usize) {
        for sh in sheets {
            let before = self.c.hits.len();
            let label = if sh.hidden { format!("{} (숨긴 시트)", sh.name) } else { sh.name.clone() };
            self.c.table(&sh.rows, &|row, col| format!("{label} {}", cell_name(row, col)));
            if sh.hidden && self.c.hits.len() > before {
                self.r.notes.push(format!("숨긴 시트 '{}'에 개인정보가 있어요", sh.name));
            }
        }
        for sh in sheets {
            self.c.beside(&sh.name, "시트 이름");
        }
        if errors > 0 {
            self.lacks(&format!("시트 {errors}개는 읽지 못했어요"));
        }
    }
}

fn xlsx(p: Package, s: &Settings, depth: u8) -> FileReport {
    let by_part: BTreeMap<&str, &[u8]> = p.parts.iter().rev().map(|(k, v)| (k.as_str(), v.as_slice())).collect();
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
    let mut d = Reading::new("xlsx", s, depth);
    d.sheets(&sheets, errors);
    for (name, data) in &p.parts {
        let n = name.to_ascii_lowercase();
        if n.starts_with("xl/worksheets/") {
            // the cells are read: what follows them has the page headers
            let sheet = sweep::part(data);
            let after = sheet.rfind("sheetData").map_or("", |i| &sheet[i..]);
            d.beside(&sweep::margins(&sweep::xml(after.split_once('>').map_or("", |x| x.1))), "머리말·꼬리말");
        } else if n.starts_with("xl/pivotcache/") {
            if name.contains("Definition") {
                let records = get(&name.replace("Definition", "Records")).unwrap_or_default();
                for rows in sweep::pivot(&sweep::part(data), &sweep::part(records)) {
                    d.c.table(&rows, &|_, _| String::from("피벗 테이블 원본"));
                }
            }
        } else if !["xl/sharedstrings.xml", "xl/styles.xml", "xl/calcchain.xml"].contains(&n.as_str()) {
            d.part(&n, data);
        }
    }
    drop(by_part);
    d.package(p);
    d.done()
}

fn xls(bytes: &[u8], cfb: Option<(&cfbkit::Cfb, &[String])>, s: &Settings, depth: u8) -> FileReport {
    let wb = match xlslegacy::open(bytes) {
        Ok(w) => w,
        Err(xlslegacy::Error::Encrypted(m)) => return shut("xls", m, s),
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
    let mut d = Reading::new("xls", s, depth);
    let markup = matches!(wb.kind(), xlslegacy::Kind::Xml2003 | xlslegacy::Kind::Html);
    d.c.track = markup;
    d.sheets(&sheets, errors);
    if markup {
        d.beside(&sweep::xml(&hanenc::detect::decode_auto(bytes).1.text), "메모·숨은 글자");
    }
    let mut stream = Cow::Borrowed(bytes);
    if let Some((c, paths)) = cfb {
        // every object put into the workbook has a storage of its own (`MBD0012ABCD/Workbook`)
        let mut objects: BTreeMap<&str, Vec<(&str, Vec<u8>)>> = BTreeMap::new();
        for (i, path) in paths.iter().enumerate() {
            let Ok(b) = c.read_entry(i) else { continue };
            match path.split_once('/') {
                Some((top, rest)) if top.starts_with("MBD") => objects.entry(top).or_default().push((rest, b)),
                None if path.eq_ignore_ascii_case("Workbook") || path.eq_ignore_ascii_case("Book") => {
                    stream = Cow::Owned(b);
                }
                None if path.ends_with("SummaryInformation") => {
                    d.about(&hanenc::decode_as(&b, hanenc::Encoding::Cp949).text.replace(char::is_control, "\n"));
                }
                _ => {}
            }
        }
        for (k, streams) in objects.values().enumerate() {
            match cfbkit::write(streams) {
                Ok(o) => d.embed(&format!("개체 {}", k + 1), &o),
                Err(_) => d.lacks("엑셀 파일 안에 든 개체를 읽지 못했어요"),
            }
        }
    }
    if !markup {
        d.beside(&sweep::xls(&stream), "메모·도형·머리말");
        let starts = [&b"\x89PNG\r\n\x1a\n"[..], b"\xFF\xD8\xFF\xE0", b"\xFF\xD8\xFF\xE1"];
        d.pictures = starts.iter().map(|p| count(&stream, p)).sum();
    }
    d.done()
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

fn word(kind: doctext::Kind, p: Package, s: &Settings, depth: u8) -> FileReport {
    let format = kind.name();
    let parts: doctext::Parts = p.parts.iter().map(|(n, d)| (n.as_str(), d.as_slice())).collect();
    // Tracked deletions are still in the file: read them too.
    let opts = doctext::Options { revisions: doctext::Revisions::Show, ..doctext::Options::default() };
    let doc = match doctext::extract_with(&parts, kind, &opts) {
        Ok(d) => d,
        Err(e) => return FileReport::unread(format, Why::Damaged, &e.to_string()),
    };
    let mut d = Reading::new(format, s, depth);
    d.c.track = true;
    Walk { c: &mut d.c, para: 0, table: 0 }.doc(&doc.blocks, None);
    if doc.has_revisions {
        d.r.notes.push(String::from("변경 내용 추적으로 지운 글자도 파일에 남아 있어 함께 살폈어요"));
    }
    // Hangul keeps the start of the text for file previews (탐색기 미리보기).
    if kind == doctext::Kind::Hwpx {
        if let Some((_, t)) = p.parts.iter().find(|(n, _)| n.eq_ignore_ascii_case("Preview/PrvText.txt")) {
            let t = String::from_utf8_lossy(t);
            d.c.text(&t, &|_| String::from("미리보기 글자"));
        }
    }
    // the reader leaves comments, charts and more out: what stands on lines it did not give
    for (name, data) in &p.parts {
        d.part(&name.to_ascii_lowercase(), data);
    }
    d.package(p);
    d.done()
}

fn hwp(bytes: &[u8], cfb: &cfbkit::Cfb, paths: &[String], s: &Settings, depth: u8) -> FileReport {
    let doc = match hwp5read::open_bytes(bytes) {
        Ok(d) => d,
        Err(hwp5read::Error::Encrypted) => return shut("hwp", "HWP", s),
        Err(e @ (hwp5read::Error::Distribution | hwp5read::Error::Drm)) => {
            return FileReport::unread("hwp", Why::Protected, &e.message());
        }
        Err(hwp5read::Error::TooLarge) => return FileReport::unread("hwp", Why::TooBig, ""),
        Err(e) => return FileReport::unread("hwp", Why::Damaged, &e.message()),
    };
    let mut d = Reading::new("hwp", s, depth);
    d.c.track = true;
    d.pictures = doc.stats.images;
    Walk { c: &mut d.c, para: 0, table: 0 }.hwp(&doc.blocks, None);
    if let Some(i) = paths.iter().position(|p| p.eq_ignore_ascii_case("PrvText")) {
        if let Ok(b) = cfb.read_entry(i) {
            let u: Vec<u16> = b.chunks_exact(2).map(|x| u16::from_le_bytes([x[0], x[1]])).collect();
            let t = String::from_utf16_lossy(&u);
            d.c.text(&t, &|_| String::from("미리보기 글자"));
        }
    }
    let mut versions = false;
    for (i, path) in paths.iter().enumerate() {
        let n = path.to_ascii_lowercase();
        let object = n.starts_with("bindata/") && n.ends_with(".ole");
        versions |= n.starts_with("dochistory/");
        if n.starts_with("bodytext/") || object {
            let Ok(raw) = cfb.read_entry(i) else { continue };
            let plain = if doc.info.compressed { zipkit::inflate::inflate(&raw, MAX_PART).ok() } else { None };
            let data = plain.unwrap_or(raw);
            if object {
                d.embed(path.rsplit('/').next().unwrap_or(path), &data);
            } else {
                d.beside(&sweep::hwp(&data), "메모·숨은 글자");
            }
        } else if n.ends_with("summaryinformation") {
            d.about(&sweep::wide(&cfb.read_entry(i).unwrap_or_default()));
        }
    }
    if versions {
        d.lacks("문서 이력에 든 이전 버전은 읽지 못했어요");
    }
    if doc.warnings.iter().any(|w| matches!(w.code, "damaged" | "missing_section")) {
        d.lacks("파일 일부가 손상되어 읽을 수 있는 데까지만 읽었어요");
    }
    d.done()
}

// ---- PowerPoint

fn slide_number(name: &str, prefix: &str) -> Option<usize> {
    name.strip_prefix(prefix)?.strip_suffix(".xml")?.parse().ok()
}

fn pptx(p: Package, s: &Settings, depth: u8) -> FileReport {
    let mut d = Reading::new("pptx", s, depth);
    d.c.track = true;
    let mut pictures = 0;
    for (prefix, label) in [("ppt/slides/slide", "슬라이드"), ("ppt/notesSlides/notesSlide", "슬라이드 노트")]
    {
        let mut slides: Vec<(usize, &Vec<u8>)> =
            p.parts.iter().filter_map(|(n, x)| slide_number(n, prefix).map(|k| (k, x))).collect();
        slides.sort_by_key(|x| x.0);
        for (k, x) in slides {
            let x = sweep::part(x);
            let t = sweep::xml(&x);
            d.c.text(&t, &|_| format!("{label} {k}"));
            pictures += usize::from(!t.contains(char::is_alphabetic) && x.contains(":blip"));
        }
    }
    for (name, data) in &p.parts {
        d.part(&name.to_ascii_lowercase(), data);
    }
    d.package(p);
    if pictures > 0 {
        d.lacks(&format!("그림만 있는 슬라이드 {pictures}개는 읽지 못했어요"));
    }
    d.done()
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

/// A document under a lock of its format that no password opens here.
fn shut(format: &'static str, how: &str, s: &Settings) -> FileReport {
    if s.password.is_none() {
        return FileReport::unread(format, Why::Locked, how);
    }
    let detail = format!("이 도구는 {format} 문서의 암호를 풀지 못해요. 직접 열어 확인하세요");
    FileReport::unread(format, Why::WrongPassword, &detail)
}

/// Why a member of an archive could not be unpacked.
fn failed(e: zipkit::Error) -> (Why, String) {
    match e {
        zipkit::Error::Limit(m) => (Why::TooBig, m.to_string()),
        zipkit::Error::Unsupported(_) => (Why::Unsupported, String::from(PACKING)),
        e => (Why::Damaged, e.to_string()),
    }
}

const PACKING: &str = "ZIP의 압축 방식이 달라 풀지 못했어요. 다른 프로그램으로 풀고 다시 살펴보세요";

/// What an Office file is made of.
#[derive(Default)]
struct Package {
    /// The XML parts (and a few text ones).
    parts: Vec<(String, Vec<u8>)>,
    /// Files that were put into the document, or why one cannot be opened.
    files: Vec<(String, Result<Vec<u8>, (Why, String)>)>,
    pictures: usize,
    /// Tables of the workbook in a database of their own (Power Pivot).
    model: bool,
}

fn package(ar: &Archive, bytes: &[u8], names: &[String]) -> Result<Package, (Why, String)> {
    let mut p = Package::default();
    let (mut total, mut inside) = (0usize, 0usize);
    let extract = |e: &Entry| ar.extract(bytes, e, MAX_PART).map_err(failed);
    for (i, e) in ar.entries.iter().enumerate() {
        if e.is_dir() {
            continue;
        }
        let l = names[i].to_ascii_lowercase();
        let ext = ext(&l);
        if matches!(ext.as_str(), "xml" | "rels" | "hpf" | "vml") || l == "mimetype" || l == "preview/prvtext.txt" {
            if e.is_encrypted() {
                return Err((Why::Locked, String::from("encrypted part")));
            }
            let d = extract(e)?;
            total += d.len();
            if total > MAX_PART {
                return Err((Why::TooBig, String::new()));
            }
            p.parts.push((names[i].clone(), d));
            continue;
        }
        let stored = ["/media/", "bindata/", "pictures/"].iter().any(|d| l.contains(d));
        // `Object 1` of OpenDocument, `afchunk.mht` of Word
        let file = l.contains("embeddings/") || l.starts_with("object ") || by_name(&l) != "other";
        if stored && (SKIP_IMAGE.contains(&ext.as_str()) || matches!(ext.as_str(), "emf" | "wmf" | "svg" | "jfif")) {
            p.pictures += 1;
        } else if file || ext == "ole" || matches!(ext.as_str(), "html" | "htm" | "mht" | "rtf") {
            let d = extract(e);
            inside += d.as_ref().map_or(0, Vec::len);
            let d = if inside > MAX_ARCHIVE { Err((Why::TooBig, String::new())) } else { d };
            p.files.push((names[i].clone(), d));
        }
        p.model |= l.starts_with("xl/model/");
    }
    Ok(p)
}

impl Reading<'_> {
    /// A part of a package (its name in lower case) that no reader took, or not all of it.
    fn part(&mut self, name: &str, data: &[u8]) {
        if ![".xml", ".vml", ".hpf"].iter().any(|e| name.ends_with(e)) || name == "[content_types].xml" {
            return;
        }
        let x = sweep::part(data);
        let text = sweep::xml(&x);
        let has = |w: &str| name.contains(w);
        if has("docprops/") || has("customxml/") || name == "meta.xml" || name.ends_with(".hpf") {
            self.about(&text);
        } else {
            let place = if has("comment") {
                "메모"
            } else if has("chart") {
                "차트"
            } else if has("drawing") || has("diagram") {
                "도형 속 글자"
            } else if has("externallink") {
                "연결된 다른 파일의 값"
            } else {
                "메모·숨은 글자"
            };
            self.beside(&text, place);
        }
        self.c.beside(&sweep::descriptions(&x), "그림 설명");
    }

    /// The files and the pictures of a package.
    fn package(&mut self, p: Package) {
        self.pictures += p.pictures;
        for (name, data) in p.files {
            let name = name.rsplit('/').next().unwrap_or(&name);
            match data {
                Ok(d) => self.embed(name, &d),
                Err((why, m)) => {
                    self.r.entries.push((name.to_string(), FileReport::unread(by_name(name), why, &m)));
                }
            }
        }
        if p.model {
            self.lacks("데이터 모델에 든 표는 읽지 못했어요");
        }
    }
}

/// What a file inside a document turns out to be.
enum Object<'a> {
    /// A file, and its name from before it was put in.
    File(Option<String>, Cow<'a, [u8]>),
    /// A chart of Hangul, as XML.
    Chart(Vec<u8>),
    Equation,
}

/// Opens the compound file that Office and Hangul put around an object of another program.
fn object(data: &[u8]) -> Object<'_> {
    // Hangul writes the size before it
    let data = data.get(4..).filter(|d| cfbkit::is_cfb(d) && !cfbkit::is_cfb(data)).unwrap_or(data);
    let whole = Object::File(None, Cow::Borrowed(data));
    let Ok(c) = cfbkit::Cfb::open(data) else { return whole };
    let read = |path: &str| c.read(path).ok();
    if let Some(d) = read("Package") {
        Object::File(None, Cow::Owned(d))
    } else if let Some(d) = read("\u{1}Ole10Native") {
        match dropped(&d) {
            Some((name, d)) => Object::File(Some(name), Cow::Owned(d.to_vec())),
            None => Object::File(None, Cow::Owned(d.get(4..).unwrap_or_default().to_vec())),
        }
    } else if let Some(d) = read("OOXMLChartContents") {
        Object::Chart(d)
    } else if c.find("Equation Native").is_some() {
        Object::Equation
    } else if let Some(d) = read("CONTENTS").filter(|d| d.starts_with(b"%PDF")) {
        Object::File(None, Cow::Owned(d))
    } else {
        whole
    }
}

/// The name and the bytes of a file that was dropped into a document (`\x01Ole10Native`): size,
/// kind, name, path, kind, the path it was copied to, the file.
fn dropped(d: &[u8]) -> Option<(String, &[u8])> {
    let text = |d: &[u8]| d.iter().position(|&b| b == 0).map(|n| n + 1);
    let sized = |d: &[u8], at: usize| {
        let n = u32::from_le_bytes(d.get(at..at + 4)?.try_into().ok()?) as usize;
        let from = at + 4;
        (n <= d.len() - from).then_some((from, from + n))
    };
    let d = d.get(4..)?.strip_prefix(b"\x02\0")?;
    let name = text(d)?;
    let path = name + text(&d[name..])?;
    let (_, copy) = sized(d, path + 4)?;
    let (from, to) = sized(d, copy)?;
    Some((hanenc::decode_as(&d[..name - 1], hanenc::Encoding::Cp949).text, &d[from..to]))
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
    if has("xl/workbook.bin") {
        let detail = "엑셀 바이너리(.xlsb): .xlsx로 저장한 뒤 다시 살펴보세요";
        return FileReport::unread("other", Why::Unsupported, detail);
    }
    if names.iter().any(|n| n.starts_with("Index/") && n.ends_with(".iwa")) {
        return FileReport::unread("other", Why::Unsupported, "애플 넘버스·페이지스·키노트");
    }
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
        // OpenDocument and HWPX lock their parts one by one, and say so here
        let manifest = names.iter().position(|n| n == "META-INF/manifest.xml");
        let manifest = manifest.and_then(|i| ar.extract(bytes, &ar.entries[i], MAX_PART).ok());
        if manifest.is_some_and(|m| sweep::part(&m).contains("encryption-data")) {
            return shut(kind, "", s);
        }
        let p = match package(&ar, bytes, &names) {
            Ok(p) => p,
            Err((why, d)) => return FileReport::unread(kind, why, &d),
        };
        return match kind {
            "xlsx" => xlsx(p, s, depth),
            "docx" => word(doctext::Kind::Docx, p, s, depth),
            "hwpx" => word(doctext::Kind::Hwpx, p, s, depth),
            "odt" => word(doctext::Kind::Odt, p, s, depth),
            _ => pptx(p, s, depth),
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
            _ => Err((Why::Unsupported, String::from(PACKING))),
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
        let d = inflate(e.method, d)
            .map_err(|x| if x.0 == Why::Unsupported { x } else { (Why::WrongPassword, String::new()) })?;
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
            ar.extract(bytes, e, MAX_PART).map_err(failed)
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
        // a name says as much as it does in a folder, unless something was found
        let named = crate::skip_by_name(n, e.uncompressed_size).filter(|_| rep.counts() == (0, 0));
        r.entries.push((n.clone(), named.unwrap_or(rep)));
    }
    // a ZIP of nothing but pictures is as much skipped as a folder of them
    if !r.partial && !r.entries.is_empty() && r.entries.iter().all(|(_, e)| e.status == Status::Skipped) {
        let pictures = r.entries.iter().any(|(_, e)| e.why == Some(Why::Image));
        r.why = Some(if pictures { Why::Image } else { Why::NotDocument });
        r.status = Status::Skipped;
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
        return hwp(bytes, &c, &paths, s, depth);
    }
    if find("Workbook").is_some() || find("Book").is_some() {
        return xls(bytes, Some((&c, &paths)), s, depth);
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
