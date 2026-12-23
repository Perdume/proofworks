//! 내 PC 개인정보 파일 찾기 (piscan): which files in a folder hold resident
//! registration numbers and other Korean personal data.
//!
//! Schools, academies, clinics and small shops are told to check the files on
//! their PCs every month and to delete or encrypt the ones holding resident
//! registration numbers. This crate is the engine of an offline page (and a
//! command line) that does that check without uploading anything:
//!
//! - [`scan_file`] reads one file of any common office format (Excel `.xlsx`
//!   and old `.xls`, Hangul `.hwpx` and `.hwp`, Word `.docx`, OpenDocument
//!   `.odt`, PowerPoint `.pptx`, PDF, CSV, text in UTF-8, CP949 or UTF-16, and
//!   ZIP archives with all of these inside) and finds personal data with
//!   [`kpii`];
//! - every find is **sure** (확실: the number is written with its separator,
//!   or the table column says what it is) or **to check** (확인 필요: the
//!   digits fit but nothing else says so, as an order number sometimes does);
//! - a file that could not be read (locked, damaged, a scan, an old `.doc`)
//!   says why, so that "nothing found" is never read as "safe";
//! - [`xlsx::workbook`] writes the result table with every value masked, and
//!   [`lock::lock`] makes an AES-256 locked ZIP copy of the files to protect.
//!
//! The command line and the WebAssembly module of the page run the same
//! functions and print the same JSON ([`out`]).
#![deny(unsafe_code)]

pub mod json;
pub mod lock;
pub mod opts;
pub mod out;
mod page;
mod pdf;
mod read;
mod sweep;
#[cfg(target_arch = "wasm32")]
pub mod wasm;
pub mod xlsx;

use std::cell::Cell;
use std::collections::{BTreeMap, BTreeSet};
use std::hash::{DefaultHasher, Hash, Hasher};

pub use kpii::Kind;
use kpii::{Confidence, Finding, KindSet, Reason};

/// The kinds looked for by default: the unique identifiers the law protects
/// most (resident, foreigner, passport and driver's licence numbers) and
/// financial numbers (card and account).
pub const DEFAULT_KINDS: [Kind; 6] = [Kind::Rrn, Kind::Frn, Kind::Passport, Kind::License, Kind::Card, Kind::Account];

/// The kinds a user may add: phone numbers and e-mail addresses.
pub const OPTIONAL_KINDS: [Kind; 2] = [Kind::Phone, Kind::Email];

/// What to look for, and the password to try on locked files.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Settings {
    /// Kinds to look for.
    pub kinds: KindSet,
    /// Birth years after this are impossible (the current year).
    pub year: u16,
    /// A password the user typed, tried on locked files (never guessed).
    pub password: Option<String>,
}

impl Default for Settings {
    fn default() -> Settings {
        Settings { kinds: kinds_of(&DEFAULT_KINDS), year: 2099, password: None }
    }
}

/// A [`KindSet`] of `kinds`.
pub fn kinds_of(kinds: &[Kind]) -> KindSet {
    kinds.iter().fold(KindSet::EMPTY, |s, k| s.with(*k))
}

/// How sure a find is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Tier {
    /// The digits fit, but nothing else says what they are.
    Check,
    /// Written with a hyphen, or under a column header that names it.
    Sure,
}

impl Tier {
    /// `sure` or `check`.
    pub fn id(self) -> &'static str {
        match self {
            Tier::Sure => "sure",
            Tier::Check => "check",
        }
    }
    /// `확실` or `확인 필요`.
    pub fn ko(self) -> &'static str {
        match self {
            Tier::Sure => "확실",
            Tier::Check => "확인 필요",
        }
    }
}

/// One distinct value of personal data in a file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Hit {
    /// What it is.
    pub kind: Kind,
    /// How sure (the surest of its occurrences).
    pub tier: Tier,
    /// The value with most of it hidden (`900101-1******`).
    pub masked: String,
    /// Where it was first seen (`명단 B3`, `2쪽`, `표 1 (3행 2열)`).
    pub place: String,
    /// The rule that found it first.
    pub reason: Reason,
    /// How many times the value occurs in the file.
    pub count: usize,
}

/// What became of a file.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    /// Read: the hits are complete (see [`FileReport::partial`]).
    Read,
    /// A document that could not be read (see [`FileReport::why`]).
    Unread,
    /// Not a document (a picture, a program, music): not looked into.
    Skipped,
}

impl Status {
    /// `read`, `unread` or `skipped`.
    pub fn id(self) -> &'static str {
        match self {
            Status::Read => "read",
            Status::Unread => "unread",
            Status::Skipped => "skipped",
        }
    }
}

/// Why a file was not read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Why {
    /// Locked with a password and none (or no matching one) was given.
    Locked,
    /// The password given does not open it.
    WrongPassword,
    /// Pictures and next to no text (a scan): what is in them was not read.
    Scanned,
    /// A PDF whose letters have no characters behind them, only shapes.
    NoText,
    /// Damaged or cut short.
    Damaged,
    /// Old Word (`.doc`, 97-2003).
    OldWord,
    /// Old PowerPoint (`.ppt`, 97-2003).
    OldPowerPoint,
    /// Hangul 97 or older (HWP 3.0).
    OldHwp,
    /// A Hangul file for distribution only, or a file under DRM.
    Protected,
    /// A document format this tool does not read.
    Unsupported,
    /// An archive other than ZIP (7z, rar, alz, egg, tar, gz, a disk image).
    Archive,
    /// Neither text nor a format this tool knows: it may be a document.
    Unknown,
    /// Larger than the tool reads.
    TooBig,
    /// A picture: text in pictures is not read.
    Image,
    /// Not a document (a program, music, a video, data).
    NotDocument,
}

impl Why {
    /// A stable id.
    pub fn id(self) -> &'static str {
        match self {
            Why::Locked => "locked",
            Why::WrongPassword => "wrong-password",
            Why::Scanned => "scanned",
            Why::NoText => "no-text",
            Why::Damaged => "damaged",
            Why::OldWord => "old-word",
            Why::OldPowerPoint => "old-powerpoint",
            Why::OldHwp => "old-hwp",
            Why::Protected => "protected",
            Why::Unsupported => "unsupported",
            Why::Archive => "archive",
            Why::Unknown => "unknown",
            Why::TooBig => "too-big",
            Why::Image => "image",
            Why::NotDocument => "not-document",
        }
    }

    /// What it means, in plain Korean.
    pub fn ko(self) -> &'static str {
        match self {
            Why::Locked => "암호가 걸려 있어 열지 않았어요. 암호를 알면 넣고 다시 살펴볼 수 있어요",
            Why::WrongPassword => "넣은 암호로 열리지 않았어요",
            Why::Scanned => "글자가 거의 없는 그림(스캔) 문서라 읽지 못했어요. 그림 속 번호는 찾지 못해요",
            Why::NoText => "글꼴에 글자 정보가 없는 PDF라 읽지 못했어요. 열어서 눈으로 확인하세요",
            Why::Damaged => "파일이 손상되었거나 잘려 있어 읽지 못했어요",
            Why::OldWord => "옛 워드(.doc) 파일은 읽지 못해요. 워드에서 .docx로 저장한 뒤 다시 살펴보세요",
            Why::OldPowerPoint => "옛 파워포인트(.ppt) 파일은 읽지 못해요. .pptx로 저장한 뒤 다시 살펴보세요",
            Why::OldHwp => "한글 97 이전(HWP 3.0) 파일은 읽지 못해요. 한글에서 .hwpx로 저장한 뒤 다시 살펴보세요",
            Why::Protected => "배포용이거나 DRM으로 보호된 문서라 읽지 못했어요",
            Why::Unsupported => "이 도구가 읽지 못하는 문서 형식이에요",
            Why::Archive => {
                "ZIP이 아닌 압축 파일(7z·rar·alz·egg·tar·gz 등)은 안을 열지 못해요. 압축을 풀고 다시 살펴보세요"
            }
            Why::Unknown => "무슨 파일인지 알 수 없어 읽지 못했어요. 문서라면 열어서 눈으로 확인하세요",
            Why::TooBig => "너무 커서 읽지 않았어요",
            Why::Image => "사진·그림이라 글자를 읽지 않았어요(신분증 사진 속 번호는 찾지 못해요)",
            Why::NotDocument => "문서가 아니라 건너뛰었어요",
        }
    }

    /// [`Status::Skipped`] for pictures and non-documents, else [`Status::Unread`].
    pub fn status(self) -> Status {
        match self {
            Why::Image | Why::NotDocument => Status::Skipped,
            _ => Status::Unread,
        }
    }
}

/// What a file held.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileReport {
    /// Format id: `xlsx`, `xls`, `csv`, `txt`, `docx`, `hwpx`, `odt`, `hwp`,
    /// `pdf`, `pptx`, `zip`, `doc`, `ppt`, `archive`, `image`, `other`.
    pub format: &'static str,
    /// Read, unread or skipped.
    pub status: Status,
    /// Why it was not read.
    pub why: Option<Why>,
    /// The engine's own words on what was wrong (for the curious), or empty.
    pub detail: String,
    /// Distinct values found, in the order first seen.
    pub hits: Vec<Hit>,
    /// Plain-Korean notes (a hidden sheet, pages that are scans, a password used).
    pub notes: Vec<String>,
    /// Part of the file could not be read (scanned pages, locked members).
    pub partial: bool,
    /// Characters of text read.
    pub chars: usize,
    /// Members of a ZIP archive by their path inside it, and files put into a document
    /// (attachments of a PDF, a workbook in a Word file).
    pub entries: Vec<(String, FileReport)>,
}

impl FileReport {
    fn new(format: &'static str) -> FileReport {
        FileReport {
            format,
            status: Status::Read,
            why: None,
            detail: String::new(),
            hits: Vec::new(),
            notes: Vec::new(),
            partial: false,
            chars: 0,
            entries: Vec::new(),
        }
    }

    fn unread(format: &'static str, why: Why, detail: &str) -> FileReport {
        FileReport { status: why.status(), why: Some(why), detail: detail.to_string(), ..FileReport::new(format) }
    }

    /// Sure and to-check counts of distinct values, the members of an archive included.
    pub fn counts(&self) -> (usize, usize) {
        let mut sure = self.hits.iter().filter(|h| h.tier == Tier::Sure).count();
        let mut check = self.hits.len() - sure;
        for (_, e) in &self.entries {
            let (s, c) = e.counts();
            sure += s;
            check += c;
        }
        (sure, check)
    }

    /// Sure and to-check counts for one kind, the members of an archive included.
    pub fn kind_counts(&self, kind: Kind) -> (usize, usize) {
        let mut sure = self.hits.iter().filter(|h| h.kind == kind && h.tier == Tier::Sure).count();
        let mut check = self.hits.iter().filter(|h| h.kind == kind && h.tier == Tier::Check).count();
        for (_, e) in &self.entries {
            let (s, c) = e.kind_counts(kind);
            sure += s;
            check += c;
        }
        (sure, check)
    }

    /// Members (at any depth) that could not be read, as paths inside the archive.
    pub fn unread_entries(&self) -> Vec<(String, Why)> {
        let mut v = Vec::new();
        for (name, e) in &self.entries {
            if let (Status::Unread, Some(w)) = (e.status, e.why) {
                v.push((name.clone(), w));
            }
            for (n, w) in e.unread_entries() {
                v.push((format!("{name}/{n}"), w));
            }
        }
        v
    }

    /// Something could not be read: the file, part of it, or a member.
    pub fn incomplete(&self) -> bool {
        self.status == Status::Unread || self.partial || self.entries.iter().any(|(_, e)| e.incomplete())
    }
}

/// Extensions of pictures: not read (text in pictures is not found).
pub const SKIP_IMAGE: [&str; 11] = ["jpg", "jpeg", "png", "gif", "bmp", "webp", "heic", "heif", "tif", "tiff", "avif"];

/// Extensions of files that are never documents (video, music, programs,
/// fonts): not read.
pub const SKIP_OTHER: [&str; 30] = [
    "mp4", "mov", "avi", "mkv", "wmv", "m4v", "flv", "webm", "mpg", "mpeg", "mp3", "wav", "flac", "m4a", "aac", "ogg",
    "wma", "exe", "dll", "msi", "sys", "ttf", "otf", "woff", "woff2", "class", "jar", "so", "dylib", "psd",
];

/// Extensions of disk images: files may be in them, and none is read.
const DISK_IMAGES: [&str; 6] = ["iso", "dmg", "vmdk", "vhd", "vhdx", "img"];

/// Largest file read, in bytes.
pub const MAX_FILE: u64 = read::MAX_FILE as u64;

/// A file that programs leave beside documents: who has one open (`~$명단.xlsx`), small
/// pictures of a folder (`Thumbs.db`), how a folder is shown.
fn is_leftover(base: &str) -> bool {
    base.starts_with("~$")
        || base.starts_with(".~lock.")
        || ["thumbs.db", "desktop.ini", ".ds_store"].contains(&base.to_ascii_lowercase().as_str())
}

/// A file that is not read at all, judged by its name and size alone:
/// pictures and other non-documents by extension, disk images, what programs
/// leave behind, and files over [`MAX_FILE`]. `None`: read it with [`scan_file`].
pub fn skip_by_name(name: &str, size: u64) -> Option<FileReport> {
    let base = name.rsplit(['/', '\\']).next().unwrap_or(name);
    let ext = base.rfind('.').filter(|&i| i > 0).map(|i| base[i + 1..].to_ascii_lowercase()).unwrap_or_default();
    if SKIP_IMAGE.contains(&ext.as_str()) {
        Some(FileReport::unread("image", Why::Image, ""))
    } else if SKIP_OTHER.contains(&ext.as_str()) || is_leftover(base) {
        Some(FileReport::unread("other", Why::NotDocument, ""))
    } else if DISK_IMAGES.contains(&ext.as_str()) {
        Some(FileReport::unread("archive", Why::Archive, &ext))
    } else if size > MAX_FILE {
        Some(FileReport::unread("other", Why::TooBig, ""))
    } else {
        None
    }
}

/// Reads one file and finds personal data in it. `name` is the file's name
/// or path (its extension helps tell `.csv` from `.txt` and `.xls` from
/// `.html`); `bytes` its content.
pub fn scan_file(name: &str, bytes: &[u8], settings: &Settings) -> FileReport {
    read::file(name, bytes, settings, 0)
}

// ---- finding and counting

/// Collects distinct finds of one file.
pub(crate) struct Collector {
    opts: kpii::Options,
    pub(crate) hits: Vec<Hit>,
    /// Where in `hits` each value is.
    known: BTreeMap<(Kind, String), usize>,
    pub(crate) chars: usize,
    /// Remember the lines given, for [`Collector::beside`].
    pub(crate) track: bool,
    /// The [`trace`] of each of them.
    seen: BTreeSet<u64>,
}

/// What a line is known by when it comes again, whatever spaces are in it. `None` for a line
/// that holds no number and no address.
fn trace(line: &str) -> Option<u64> {
    if line.chars().filter(|c| c.is_numeric()).take(6).count() < 6 && !line.contains('@') {
        return None;
    }
    let mut h = DefaultHasher::new();
    line.chars().filter(|c| !c.is_whitespace()).for_each(|c| c.hash(&mut h));
    Some(h.finish())
}

/// A mark that takes no room: zero-width spaces, direction marks, byte order mark.
fn is_unseen(c: char) -> bool {
    matches!(c, '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2060}'..='\u{2069}' | '\u{feff}')
}

/// The value that identifies a find within a file: digits for numbers,
/// lower case for e-mail addresses.
fn key(kind: Kind, value: &str) -> String {
    match kind {
        Kind::Email => value.to_lowercase(),
        Kind::Passport | Kind::Plate | Kind::Address | Kind::Name => {
            value.chars().filter(|c| !c.is_whitespace() && *c != '-').collect()
        }
        _ => value
            .chars()
            .map(|c| if matches!(c, '０'..='９') { char::from_u32(c as u32 - 0xFEE0).unwrap_or(c) } else { c })
            .filter(char::is_ascii_digit)
            .collect(),
    }
}

impl Collector {
    pub(crate) fn new(s: &Settings) -> Collector {
        let opts = kpii::Options { kinds: s.kinds, min_confidence: Confidence::Medium, latest_birth_year: s.year };
        Collector { opts, hits: Vec::new(), known: BTreeMap::new(), chars: 0, track: false, seen: BTreeSet::new() }
    }

    fn see(&mut self, text: &str) {
        if self.track {
            self.seen.extend(text.split(['\n', '\t']).filter_map(trace));
        }
    }

    fn add(&mut self, f: &Finding, value: &str, header: Option<Kind>, place: &dyn Fn() -> String) {
        let tier = match f.kind {
            Kind::Rrn | Kind::Frn => {
                let apart = |c: char| !c.is_numeric() && !is_unseen(c);
                // a space or a dot stands between a date and an amount too
                let hyphen = value.chars().any(|c| apart(c) && !c.is_whitespace() && !matches!(c, '.' | '．'));
                let column = matches!(header, Some(Kind::Rrn | Kind::Frn));
                let backed = f.confidence == Confidence::High && value.contains(apart);
                if hyphen || column || backed || f.reason == Reason::ExcelZero { Tier::Sure } else { Tier::Check }
            }
            k => {
                if f.confidence == Confidence::High || header == Some(k) {
                    Tier::Sure
                } else {
                    Tier::Check
                }
            }
        };
        let k = (f.kind, key(f.kind, value));
        if let Some(&i) = self.known.get(&k) {
            let h = &mut self.hits[i];
            h.count += 1;
            if tier > h.tier {
                h.tier = tier;
            }
            return;
        }
        let detail = f.detail.min(value.len());
        let detail = if value.is_char_boundary(detail) { detail } else { 0 };
        self.known.insert(k, self.hits.len());
        self.hits.push(Hit {
            kind: f.kind,
            tier,
            masked: kpii::mask_one(f.kind, value, detail, kpii::Style::Partial).replace(char::is_control, " "),
            place: place(),
            reason: f.reason,
            count: 1,
        });
    }

    /// Free text: paragraphs, pages, lines. `place` names the position of a byte offset.
    pub(crate) fn text(&mut self, text: &str, place: &dyn Fn(usize) -> String) {
        self.chars += text.chars().count();
        self.see(text);
        for f in kpii::scan(text, &self.opts) {
            let v = &text[f.start..f.end];
            self.add(&f, v, None, &|| place(f.start));
        }
    }

    /// Text from beside the body of a document, or the whole of it in a second reading: only
    /// the lines not given before are new. What they repeat is not counted again.
    pub(crate) fn beside(&mut self, text: &str, place: &str) {
        let mut fresh = Vec::new();
        let mut at = 0;
        for line in text.split_inclusive(['\n', '\t']) {
            if trace(line).is_some_and(|t| self.seen.insert(t)) {
                fresh.push(at..at + line.len());
            }
            at += line.len();
        }
        if fresh.is_empty() {
            return;
        }
        for f in kpii::scan(text, &self.opts) {
            if fresh.get(fresh.partition_point(|l| l.end <= f.start)).is_none_or(|l| f.start < l.start) {
                continue;
            }
            let v = &text[f.start..f.end];
            let known = self.known.get(&(f.kind, key(f.kind, v))).map(|&i| (i, self.hits[i].count));
            self.add(&f, v, None, &|| place.to_string());
            if let Some((i, count)) = known {
                self.hits[i].count = count;
            }
        }
    }

    /// A table: every cell is read with what its column is called ([`Heads`]), or the label to
    /// its left, as context. `place(row, col)` names a cell.
    pub(crate) fn table(&mut self, rows: &[Vec<String>], place: &dyn Fn(usize, usize) -> String) {
        let mut heads = Heads::new(rows);
        let none = Label::default();
        for (ri, row) in rows.iter().enumerate() {
            let named = heads.read(row);
            let mut left = "";
            for (ci, cell) in row.iter().enumerate() {
                if cell.trim().is_empty() {
                    continue;
                }
                self.chars += cell.chars().count();
                self.see(cell);
                let before = std::mem::replace(&mut left, cell);
                let beside = Label::beside(cell, before);
                let column = if named { &none } else { heads.names.get(ci).unwrap_or(&none) };
                let head = match &beside {
                    Some(l) if matches!(l.kind, Some(Kind::Rrn | Kind::Frn)) || !column.names => l,
                    _ => column,
                };
                let digits = float_cell(cell);
                let cell = digits.as_deref().unwrap_or(cell);
                for f in kpii::scan_cell(cell, &head.text, &self.opts) {
                    let v = &cell[f.start..f.end];
                    self.add(&f, v, head.kind, &|| place(ri, ci));
                }
                if let Some(n) = Halves::at(row, ci) {
                    let of = |i: usize| heads.names.get(i).unwrap_or(&none);
                    // the second half has the first one's name, its own, or none; under any
                    // other it is a value of that column (`접수일 | 금액`)
                    let label = Some(Label::new(before)).filter(Label::person).or_else(|| {
                        let alone = of(n.second).text.is_empty() || of(n.second).person();
                        [of(ci), of(n.second)].into_iter().find(|l| l.person() && alone).cloned()
                    });
                    let text = label.as_ref().map_or("", |l| &l.text);
                    for f in kpii::scan_cell(&n.number, text, &self.opts) {
                        // without a name the hyphen's cell and the check digit have to say it
                        if label.is_some() || (n.hyphen && f.confidence == Confidence::High) {
                            self.add(&f, &n.number[f.start..f.end], Some(f.kind), &|| place(ri, ci));
                        }
                    }
                }
            }
        }
    }
}

/// What a column, or the cell to its right, is called.
#[derive(Clone, Default)]
struct Label {
    text: String,
    kind: Option<Kind>,
    /// It says what is written there (`주민등록번호`, `주문번호`), unlike any other word.
    names: bool,
}

impl Label {
    fn new(cell: &str) -> Label {
        let text = cell.trim();
        // longer texts mention such words, they are no names
        if text.chars().nth(100).is_some() {
            return Label { text: text.chars().take(100).collect(), ..Label::default() };
        }
        let kind = kpii::header_kind(text);
        let plain: String = text.to_lowercase().split_whitespace().collect();
        let names = kind.is_some()
            || ["번호", "코드"].iter().any(|w| plain.contains(w))
            || ["번", "no", "no.", "id"].iter().any(|w| plain.ends_with(w));
        Label { text: text.to_string(), kind, names }
    }

    /// A resident registration number stands here, or a half of one (`뒷자리`).
    fn person(&self) -> bool {
        matches!(self.kind, Some(Kind::Rrn | Kind::Frn)) || self.text.contains("뒷자리")
    }

    /// The label to the left of a number, when the cell there is one.
    fn beside(cell: &str, left: &str) -> Option<Label> {
        let number = cell.chars().filter(|c| c.is_numeric()).count() >= 7;
        if !number || !left.contains(char::is_alphabetic) {
            return None;
        }
        Some(Label::new(left)).filter(|l| l.names)
    }
}

/// A registration number in cells beside one another: its halves, with or without a cell for
/// the hyphen, or a box for each digit.
struct Halves {
    /// The number, with a hyphen.
    number: String,
    /// The column its second half begins in.
    second: usize,
    /// The hyphen has a cell.
    hyphen: bool,
}

impl Halves {
    fn at(row: &[String], first: usize) -> Option<Halves> {
        let mut number = String::new();
        let (mut cells, mut empty) = (0, 0);
        let (mut second, mut hyphen) = (None, false);
        for (i, cell) in row.iter().enumerate().skip(first) {
            let c = cell.trim();
            if c.is_empty() {
                // merged cells leave empty ones behind
                empty += 1;
                if empty > 2 {
                    return None;
                }
                continue;
            }
            empty = 0;
            let dash = matches!(c, "-" | "–" | "—" | "−" | "‑" | "－" | "ㅡ");
            if !dash && !(c.len() <= 7 && c.bytes().all(|b| b.is_ascii_digit())) {
                return None;
            }
            // a sheet of numbers drops the zeros a birth date begins with
            if (dash || c.len() == 7) && cells == 1 && (3..6).contains(&number.len()) {
                number.insert_str(0, &"000"[..6 - number.len()]);
            }
            if number.len() == 6 {
                second = second.or(Some(i)).filter(|_| !dash);
            }
            if dash {
                if number.len() != 6 || hyphen {
                    return None;
                }
                hyphen = true;
                continue;
            }
            number.push_str(c);
            cells += 1;
            match number.len() {
                13 => {
                    number.insert(6, '-');
                    return Some(Halves { number, second: second?, hyphen });
                }
                14.. => return None,
                7.. if second.is_none() => return None,
                _ => {}
            }
        }
        None
    }
}

/// A number of seven digits or more by itself, or an e-mail address: a value and no name.
/// A date is none, as titles have one.
fn is_value(cell: &str) -> bool {
    if cell.contains('@') {
        return true;
    }
    if cell.contains(char::is_alphabetic) {
        return false;
    }
    let digits: String = cell.chars().filter(char::is_ascii_digit).collect();
    digits.len() >= 7 && !(digits.len() == 8 && (digits.starts_with("19") || digits.starts_with("20")))
}

/// What the columns are called at the row being read. Above the row that names them a sheet
/// has titles and notes, and further tables may stand below the first.
struct Heads {
    names: Vec<Label>,
    /// The table is a list: a single cell in every row.
    list: bool,
    /// The row before was empty or a title, so that a table may begin here.
    open: bool,
}

impl Heads {
    fn new(rows: &[Vec<String>]) -> Heads {
        let list = rows.iter().all(|r| r.iter().filter(|c| !c.trim().is_empty()).count() < 2);
        Heads { names: Vec::new(), list, open: true }
    }

    /// Takes the names in `row`, if it has any and no value stands beside them.
    fn read(&mut self, row: &[String]) -> bool {
        let filled = row.iter().filter(|c| !c.trim().is_empty()).count();
        let values = row.iter().any(|c| is_value(c));
        let begins = std::mem::replace(&mut self.open, filled < 2 && !values);
        if filled == 0 || values {
            return false;
        }
        let labels: Vec<Label> = row.iter().map(|c| Label::new(c)).collect();
        let named = labels.iter().filter(|l| l.names).count();
        // the first row of several words is the header when no word is known
        if named == 0 && !(self.names.is_empty() && (filled > 1 || self.list)) {
            return false;
        }
        // one such word in the middle of a table is a value (`전화` under `신청 방법`)
        let anew = named > 1 || begins || self.list;
        if self.names.len() < labels.len() {
            self.names.resize(labels.len(), Label::default());
        }
        for (old, new) in self.names.iter_mut().zip(labels) {
            if !new.text.is_empty() && (!old.names || (new.names && anew)) {
                *old = new;
            }
        }
        true
    }
}

/// The digits of a whole number, however a program wrote it down. `None` for a number with
/// a fraction, and past 2^53, where a float no longer holds every digit.
pub(crate) fn whole(v: f64) -> Option<String> {
    (v.fract() == 0.0 && v.abs() <= 9_007_199_254_740_992.0).then(|| format!("{v:.0}"))
}

/// The digits of a cell whose text is a whole number written as a float: a program that
/// read `9001011234567` as a number writes `9001011234567.0` or `9.001011234567E12`.
fn float_cell(cell: &str) -> Option<String> {
    let t = cell.trim();
    if !t.starts_with(|c: char| c.is_ascii_digit()) || !t.contains(['.', 'E', 'e']) {
        return None;
    }
    t.parse().ok().and_then(whole)
}

/// `A1`-style name of a cell (row and column from 0).
pub fn cell_name(row: usize, col: usize) -> String {
    format!("{}{}", ooxml::col_name(col), row + 1)
}

/// Numbers the lines of a text for offsets that grow, reading each stretch once.
pub(crate) struct Lines<'a> {
    text: &'a [u8],
    /// The offset asked for last, and its line.
    last: Cell<(usize, usize)>,
}

impl<'a> Lines<'a> {
    pub(crate) fn new(text: &'a str) -> Lines<'a> {
        Lines { text: text.as_bytes(), last: Cell::new((0, 1)) }
    }

    /// The line (from 1) of the byte offset `at`.
    pub(crate) fn of(&self, at: usize) -> usize {
        let at = at.min(self.text.len());
        let (from, line) = if self.last.get().0 <= at { self.last.get() } else { (0, 1) };
        let line = line + self.text[from..at].iter().filter(|&&b| b == b'\n').count();
        self.last.set((at, line));
        line
    }
}
