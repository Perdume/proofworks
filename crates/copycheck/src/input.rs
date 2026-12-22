//! Reading one assignment file into the text that is compared: what kind of file it is (by its
//! bytes, not its name), unpacking the package with zipkit, text files through hanenc (and
//! [`markup`] when they are a web page, Hangul's XML file or a notebook), the body through
//! doctext, Hangul's binary format through hwp5read and PDF through pdfpages + pdftext.
//!
//! Adapted from doccompare's `input.rs` (this bundle cannot depend on doccompare: both export
//! the same WASM symbols). The differences: tracked changes are always accepted (the text as
//! submitted), page headers and footers are kept apart (they are a page's margin, not the
//! student's writing), and footnotes and endnotes come after the body.

use crate::markup;
use doctext::{Block, Doc, NoteKind, Para, Table};
use zipkit::read::Archive;

/// What was read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Format {
    Docx,
    Hwpx,
    /// Hangul's binary format (HWP 5.0), read by hwp5read.
    Hwp,
    Odt,
    Txt,
    /// A web page: the text it shows.
    Html,
    /// Hangul's XML format (HWPML).
    Hml,
    /// A Jupyter notebook: what was typed into its cells, not the outputs.
    Ipynb,
    /// A PDF file, read by pdftext (paragraphs rebuilt from its lines).
    Pdf,
}

impl Format {
    pub fn id(self) -> &'static str {
        match self {
            Format::Docx => "docx",
            Format::Hwpx => "hwpx",
            Format::Hwp => "hwp",
            Format::Odt => "odt",
            Format::Txt => "txt",
            Format::Html => "html",
            Format::Hml => "hml",
            Format::Ipynb => "ipynb",
            Format::Pdf => "pdf",
        }
    }

    pub fn label_ko(self) -> &'static str {
        match self {
            Format::Docx => "워드 문서",
            Format::Hwpx => "한글 문서(HWPX)",
            Format::Hwp => "한글 문서(HWP)",
            Format::Odt => "ODT 문서",
            Format::Txt => "텍스트 파일",
            Format::Html => "웹 문서(HTML)",
            Format::Hml => "한글 문서(HML)",
            Format::Ipynb => "주피터 노트북(IPYNB)",
            Format::Pdf => "PDF",
        }
    }
}

/// Why a file is not compared, in words for the teacher who dropped it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LoadError {
    /// Hangul 97 and older (HWP 3.0).
    Hwp3,
    /// A Hangul document locked by its author (password, distribution, DRM): hwp5read's
    /// sentence.
    Locked(String),
    /// Old binary Word file (.doc).
    Doc,
    /// A PDF whose pages are all pictures (a scan), bare or with a stamped line on them: no
    /// text to compare.
    PdfScanned,
    /// A PDF with no text and no pictures.
    PdfEmpty,
    /// A PDF whose fonts do not say which letters they draw.
    PdfUnmapped,
    /// A PDF protected with a password.
    PdfLocked,
    /// A PDF that pdfpages cannot read (its reason).
    PdfBroken(String),
    /// An Office file protected with a password.
    Encrypted,
    Spreadsheet,
    Presentation,
    Rtf,
    /// A document in one XML file (Word 2003, flat ODT), or a page or letter packed as mail
    /// (`.mht`, `.eml`, or one of them in a .docx).
    Packed,
    /// A link to a document kept elsewhere (`.gdoc`, `.url`, `.webloc`, `.lnk`), or to a folder.
    Link,
    Image,
    /// A ZIP archive inside a ZIP archive (only one level is unpacked).
    NestedZip,
    /// A file in a ZIP archive that has a password.
    ZipEncrypted,
    /// A ZIP archive with no file in it.
    ZipEmpty,
    /// The package or its XML is damaged.
    Broken(String),
    /// Bytes that are not text.
    Binary,
    /// A document with no letters or digits in it.
    Empty,
    /// Over the size limit.
    TooBig,
    /// A file in a ZIP archive that is past the limit for all of them.
    ZipTooBig,
    /// A file or folder that the page could not open.
    Unopened,
}

impl LoadError {
    pub fn id(&self) -> &'static str {
        match self {
            LoadError::Hwp3 => "hwp3",
            LoadError::Locked(_) => "locked",
            LoadError::Doc => "doc",
            LoadError::PdfScanned => "pdf-scanned",
            LoadError::PdfEmpty => "pdf-empty",
            LoadError::PdfUnmapped => "pdf-unmapped",
            LoadError::PdfLocked => "pdf-locked",
            LoadError::PdfBroken(_) => "pdf-broken",
            LoadError::Encrypted => "encrypted",
            LoadError::Spreadsheet => "spreadsheet",
            LoadError::Presentation => "presentation",
            LoadError::Rtf => "rtf",
            LoadError::Packed => "packed",
            LoadError::Link => "link",
            LoadError::Image => "image",
            LoadError::NestedZip => "nested-zip",
            LoadError::ZipEncrypted => "zip-encrypted",
            LoadError::ZipEmpty => "zip-empty",
            LoadError::Broken(_) => "broken",
            LoadError::Binary => "binary",
            LoadError::Empty => "empty",
            LoadError::TooBig => "too-big",
            LoadError::ZipTooBig => "zip-too-big",
            LoadError::Unopened => "unopened",
        }
    }

    /// One or two sentences: what the file is and what to do.
    pub fn message_ko(&self) -> String {
        if let LoadError::Locked(m) = self {
            return m.clone();
        }
        String::from(match self {
            LoadError::Hwp3 => {
                "한글 97 이전에 만든 아주 옛 한글 파일이에요. 한글에서 [파일 → 다른 이름으로 저장하기]로 'HWPX 문서'나 '한글 문서(.hwp)'로 다시 저장하면 비교할 수 있어요."
            }
            LoadError::Locked(_) => unreachable!(),
            LoadError::Doc => {
                "옛 워드 파일(.doc)은 아직 읽지 못해요. 워드에서 'Word 문서(.docx)'로 다시 저장하면 비교할 수 있어요."
            }
            LoadError::PdfScanned => {
                "쪽이 모두 그림인 PDF예요(종이를 스캔하거나 찍은 것). 그림 속 글자는 읽지 못해서 비교하지 않았어요. 원본 파일(한글·워드)을 받아 주세요."
            }
            LoadError::PdfEmpty => "글자가 하나도 없는 PDF예요.",
            LoadError::PdfUnmapped => {
                "글꼴에 글자 정보가 없는 PDF라 어떤 글자인지 알 수 없어요(글을 복사해 붙이면 깨져 보여요). 원본 파일(한글·워드)을 받아 주세요."
            }
            LoadError::PdfLocked => "암호가 걸린 PDF예요. 암호를 넣어 연 뒤 암호 없이 다시 저장하면 비교할 수 있어요.",
            LoadError::PdfBroken(_) => "PDF를 읽지 못했어요. 파일이 손상됐을 수 있어요.",
            LoadError::Encrypted => "암호가 걸린 문서예요. 암호를 풀고 다시 저장하면 비교할 수 있어요.",
            LoadError::Spreadsheet => "엑셀 같은 표 계산 파일이에요. 과제 문서(한글·워드·PDF·텍스트)만 비교해요.",
            LoadError::Presentation => "발표 자료 파일이에요. 과제 문서(한글·워드·PDF·텍스트)만 비교해요.",
            LoadError::Rtf => "RTF 문서예요. 워드에서 'Word 문서(.docx)'로 저장하면 비교할 수 있어요.",
            LoadError::Packed => {
                "XML이나 웹 보관 파일(.mht), 메일로 저장한 문서예요. 열어서 한글 문서(.hwpx)나 Word 문서(.docx)로 다시 저장하면 비교할 수 있어요."
            }
            LoadError::Link => {
                "글이 들어 있지 않은 바로가기예요. 바로가기가 여는 문서를 Word 문서(.docx)나 PDF로 저장해 넣어 주세요."
            }
            LoadError::Image => "사진이나 그림 파일이에요. 글자가 담긴 과제 문서만 비교해요.",
            LoadError::NestedZip => "압축파일 안의 압축파일이에요. 풀어서 따로 놓아 주세요.",
            LoadError::ZipEncrypted => "암호가 걸린 압축파일 속 파일이에요. 압축을 풀어 따로 놓아 주세요.",
            LoadError::ZipEmpty => "파일이 하나도 들어 있지 않은 압축파일이에요. 과제 파일을 다시 받아 주세요.",
            LoadError::Broken(_) => "파일이 손상되어 읽을 수 없어요. 문서를 만든 프로그램에서 다시 저장해 보세요.",
            LoadError::Binary => {
                "글자를 읽을 수 없는 파일이에요. 한글(.hwp, .hwpx), 워드(.docx), ODT, PDF, 텍스트(.txt) 파일을 놓아 주세요."
            }
            LoadError::Empty => "글자가 없는 문서예요(빈 문서이거나 그림만 있음).",
            LoadError::TooBig => "파일이 너무 커요(풀면 256MB 넘음).",
            LoadError::ZipTooBig => {
                "압축파일 속 파일이 모두 512MB를 넘어 이 파일은 읽지 않았어요. 나누어 넣거나 압축을 풀어 넣어 주세요."
            }
            LoadError::Unopened => {
                "파일이나 폴더를 열지 못했어요(다른 프로그램이 쓰고 있거나, 아직 내려받지 않은 클라우드 파일일 수 있어요). 이 컴퓨터에 복사한 뒤 다시 넣어 주세요."
            }
        })
    }
}

/// A document ready to compare.
#[derive(Clone, Debug)]
pub struct Loaded {
    pub format: Format,
    /// The text compared: paragraphs one per line, table rows as tab-separated cells,
    /// footnotes and endnotes after the body; page headers and footers left out.
    pub text: String,
    /// The page headers left out of `text`, each once (in a PDF, the lines found running).
    pub headers: Vec<String>,
    /// The page footers left out of `text`, each once.
    pub footers: Vec<String>,
    /// Text encoding of a text file (`utf-8`, `cp949`, ...).
    pub encoding: Option<&'static str>,
    /// What the reader left out or changed, in Korean.
    pub warnings: Vec<String>,
    /// What of the file could not be read and so was not compared, in Korean; `None` when its
    /// whole text was.
    pub unread: Option<String>,
    /// Pictures in the document (in a PDF, pages with a picture): letters in them are not read.
    pub pictures: usize,
}

/// Under this many letters beside pictures, the essay may well be in the pictures.
const FEW_LETTERS: usize = 100;

/// Largest part unpacked from one package.
pub const MAX_PART: usize = 256 << 20;

fn contains(hay: &[u8], needle: &[u8]) -> bool {
    !needle.is_empty() && hay.windows(needle.len()).any(|w| w == needle)
}

fn utf16le(s: &str) -> Vec<u8> {
    s.encode_utf16().flat_map(|u| u.to_le_bytes()).collect()
}

/// Whether `bytes` is a ZIP archive (a document package or an archive of files).
pub fn is_zip(bytes: &[u8]) -> bool {
    bytes.starts_with(b"PK\x03\x04") || bytes.starts_with(b"PK\x05\x06")
}

/// The kind of document a ZIP package holds, if it is one (Word, Hangul, ODT; Excel and
/// PowerPoint are refused as such), or `None` for an archive of files.
pub fn package_kind(names: &[String], mimetype: &str) -> Option<Result<doctext::Kind, LoadError>> {
    let has = |n: &str| names.iter().any(|x| x.eq_ignore_ascii_case(n));
    let docx = has("word/document.xml") || (has("_rels/.rels") && names.iter().any(|n| n.starts_with("word/")));
    Some(if docx {
        Ok(doctext::Kind::Docx)
    } else if mimetype == "application/hwp+zip" || has("Contents/content.hpf") || has("Contents/section0.xml") {
        Ok(doctext::Kind::Hwpx)
    } else if mimetype.starts_with("application/vnd.oasis.opendocument.text") {
        Ok(doctext::Kind::Odt)
    } else if has("xl/workbook.xml") || mimetype.contains("spreadsheet") {
        Err(LoadError::Spreadsheet)
    } else if has("ppt/presentation.xml") || mimetype.contains("presentation") {
        Err(LoadError::Presentation)
    } else if has("content.xml") && has("META-INF/manifest.xml") {
        Ok(doctext::Kind::Odt)
    } else {
        return None;
    })
}

/// The text of a document: see [`Loaded::text`].
pub fn text_of(doc: &Doc) -> String {
    let mut body: Vec<String> = Vec::new();
    let mut notes: Vec<String> = Vec::new();
    blocks_text(&doc.blocks, &mut body, &mut notes);
    if !notes.is_empty() {
        body.push(String::new());
        body.extend(notes);
    }
    body.join("\n")
}

/// The texts of the page headers or footers in a document, each once.
fn margins(blocks: &[Block], kind: NoteKind) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for b in blocks {
        let Block::Note(n) = b else { continue };
        let inner = match n.kind == kind {
            true => vec![text_of(&Doc { blocks: n.blocks.clone(), ..Doc::default() })],
            false => margins(&n.blocks, kind),
        };
        for t in inner {
            if !out.contains(&t) {
                out.push(t);
            }
        }
    }
    out
}

fn blocks_text(blocks: &[Block], out: &mut Vec<String>, notes: &mut Vec<String>) {
    for b in blocks {
        match b {
            Block::Para(p) => out.push(para_text(p)),
            Block::Table(t) => out.extend(table_lines(t)),
            Block::Note(n) => match n.kind {
                NoteKind::Header | NoteKind::Footer => {}
                NoteKind::Footnote | NoteKind::Endnote => {
                    let mut inner = Vec::new();
                    let mut nested = Vec::new();
                    blocks_text(&n.blocks, &mut inner, &mut nested);
                    inner.extend(nested);
                    let text = inner.join("\n");
                    if !text.trim().is_empty() {
                        notes.push(if n.label.is_empty() { text } else { format!("{} {}", n.label, text) });
                    }
                }
            },
        }
    }
}

fn para_text(p: &Para) -> String {
    if p.list_label.is_empty() { p.text.clone() } else { format!("{} {}", p.list_label, p.text.trim_start()) }
}

fn table_lines(t: &Table) -> Vec<String> {
    t.rows.iter().map(|r| r.iter().map(|c| c.replace(['\n', '\t'], " ")).collect::<Vec<_>>().join("\t")).collect()
}

/// Reads one file.
pub fn load(bytes: &[u8]) -> Result<Loaded, LoadError> {
    let mut l = read(bytes)?;
    let letters = l.text.chars().filter(|c| c.is_alphanumeric()).count();
    if l.unread.is_none() && l.pictures > 0 && letters < FEW_LETTERS {
        // a name line and the photo of a handwritten page, say
        l.unread = Some(format!(
            "글자는 {letters}자뿐이고 {}. 그림 속 글자는 읽지 못하니 파일을 열어 확인해 주세요.",
            pictures_ko(l.format, l.pictures)
        ));
    }
    Ok(l)
}

/// `그림이 3장 있어요`, for a PDF `그림이 있는 쪽이 3쪽이에요`.
pub fn pictures_ko(format: Format, n: usize) -> String {
    match format {
        Format::Pdf => format!("그림이 있는 쪽이 {n}쪽이에요"),
        _ => format!("그림이 {n}장 있어요"),
    }
}

fn read(bytes: &[u8]) -> Result<Loaded, LoadError> {
    let head = &bytes[..bytes.len().min(16)];
    if is_zip(head) {
        return load_package(bytes);
    }
    if head.starts_with(b"\xD0\xCF\x11\xE0\xA1\xB1\x1A\xE1") {
        // Compound file: Hangul (HWP 5.0), old Word, or an encrypted OOXML package.
        match hwp5read::open_bytes(bytes) {
            Ok(d) => return from_hwp(d),
            Err(e @ (hwp5read::Error::Encrypted | hwp5read::Error::Distribution | hwp5read::Error::Drm)) => {
                return Err(LoadError::Locked(e.message()));
            }
            Err(hwp5read::Error::NotHwp | hwp5read::Error::Cfb(_)) => {}
            Err(e) => return Err(LoadError::Broken(e.message())),
        }
        let scan = &bytes[..bytes.len().min(64 << 20)];
        return Err(if contains(scan, &utf16le("EncryptedPackage")) {
            LoadError::Encrypted
        } else if contains(scan, &utf16le("WordDocument")) {
            LoadError::Doc
        } else if contains(scan, &utf16le("Workbook")) || contains(scan, &utf16le("Book")) {
            LoadError::Spreadsheet
        } else if contains(scan, &utf16le("PowerPoint Document")) {
            LoadError::Presentation
        } else if contains(scan, &utf16le("HwpSummaryInformation")) || contains(scan, &utf16le("FileHeader")) {
            LoadError::Broken(String::from("한글 문서의 구조를 읽을 수 없어요"))
        } else {
            LoadError::Binary
        });
    }
    if bytes.starts_with(b"HWP Document File") {
        return Err(LoadError::Hwp3);
    }
    let start = &bytes[..bytes.len().min(1024)];
    let mut damaged = None;
    if let Some(at) = start.windows(5).position(|w| w == b"%PDF-") {
        let before = start[..at].strip_prefix(b"\xEF\xBB\xBF").unwrap_or(&start[..at]);
        let quoted = before.iter().any(|b| b.is_ascii_alphanumeric() || !b.is_ascii());
        let version = start.get(at + 5).is_some_and(u8::is_ascii_digit);
        match crate::pdf::read(bytes) {
            Ok(r) => return Ok(from_pdf(r)),
            // a text about PDF files has the mark in it too: read below, if it is one
            Err(e @ LoadError::PdfBroken(_)) if quoted || !version => damaged = Some(e),
            Err(e) => return Err(e),
        }
    }
    let binary = damaged.unwrap_or(LoadError::Binary);
    if bytes.starts_with(b"{\\rtf") {
        return Err(LoadError::Rtf);
    }
    if head.starts_with(b"L\0\0\0\x01\x14\x02\0") {
        // a Windows shortcut (.lnk): the document stayed on the student's computer
        return Err(LoadError::Link);
    }
    // A text may start with the letters of a picture ("BMI와 건강"), but every picture has zero
    // bytes in its header.
    let picture = head.starts_with(b"\x89PNG")
        || head.starts_with(b"\xFF\xD8\xFF")
        || head.starts_with(b"GIF8")
        || head.starts_with(b"BM")
        || head.starts_with(b"II*\0")
        || head.starts_with(b"MM\0*")
        || (head.starts_with(b"RIFF") && head.get(8..12) == Some(b"WEBP"))
        || head.get(4..12).is_some_and(|h| h.starts_with(b"ftyp"));
    if picture && bytes.contains(&0) {
        return Err(LoadError::Image);
    }
    let (det, dec) = hanenc::detect::decode_auto(bytes);
    let utf16 = matches!(det.encoding, hanenc::Encoding::Utf16Le | hanenc::Encoding::Utf16Be);
    if !utf16 && bytes.contains(&0) {
        return Err(binary);
    }
    let chars = dec.text.chars().count().max(1);
    let controls = dec.text.chars().filter(|c| c.is_control() && !matches!(c, '\n' | '\r' | '\t' | '\u{c}')).count();
    // A few stray control characters in a short note are still text; a file of them is not.
    if dec.errors * 20 > chars || (controls >= 16 && controls * 20 > chars) {
        return Err(binary);
    }
    let text = dec.text.trim_start_matches('\u{feff}').replace("\r\n", "\n").replace('\r', "\n");
    let mut l = Loaded {
        format: Format::Txt,
        text: String::new(),
        headers: Vec::new(),
        footers: Vec::new(),
        encoding: Some(det.encoding.name()),
        warnings: match dec.errors {
            0 => Vec::new(),
            n => vec![format!("깨져서 알 수 없는 글자 {n}개는 빼고 비교했어요.")],
        },
        unread: None,
        pictures: 0,
    };
    match markup::kind(&text) {
        None => l.text = text,
        Some(markup::Kind::Html) => {
            l.format = Format::Html;
            (l.text, l.pictures) = markup::html(&text);
        }
        Some(markup::Kind::Hml) => {
            let (blocks, pictures) = markup::hml(&text).map_err(|e| LoadError::Broken(String::from(e.msg)))?;
            l.format = Format::Hml;
            l.headers = margins(&blocks, NoteKind::Header);
            l.footers = margins(&blocks, NoteKind::Footer);
            l.text = text_of(&Doc { blocks, ..Doc::default() });
            l.pictures = pictures;
        }
        Some(markup::Kind::Notebook) => {
            l.format = Format::Ipynb;
            (l.text, l.pictures) = markup::notebook(&text).ok_or_else(|| LoadError::Broken(String::from("JSON")))?;
        }
        Some(markup::Kind::Packed) => return Err(LoadError::Packed),
        Some(markup::Kind::Link) => return Err(LoadError::Link),
    }
    Ok(l)
}

/// The entry names of an archive, as text: UTF-8 when the archive says so or the bytes are
/// UTF-8 (macOS writes UTF-8 without saying so), else CP949 (Windows' Korean archives);
/// composed to NFC (macOS writes Hangul names decomposed).
pub fn entry_names(archive: &Archive) -> Vec<String> {
    archive
        .entries
        .iter()
        .map(|e| {
            let raw = e.unicode_path().unwrap_or(&e.name);
            let s = match std::str::from_utf8(raw) {
                Ok(s) => s.to_string(),
                Err(_) if e.utf8_flag() || e.unicode_path().is_some() => String::from_utf8_lossy(raw).into_owned(),
                Err(_) => hanenc::cp949::decode(raw).text,
            };
            simdoc::nfc(&s.replace('\\', "/")).trim_start_matches('/').to_string()
        })
        .collect()
}

/// A picture stored in a package: Word keeps them in `word/media/`, Hangul in `BinData/`, ODT
/// in `Pictures/`. EMF and WMF are left out: they are mostly formulas and charts.
fn is_picture(name: &str) -> bool {
    let l = name.to_ascii_lowercase();
    ["word/media/", "bindata/", "pictures/"].iter().any(|d| l.starts_with(d))
        && ["png", "jpg", "jpeg", "jfif", "gif", "bmp", "tif", "tiff", "webp", "heic", "svg"]
            .iter()
            .any(|e| l.rsplit_once('.').is_some_and(|(_, x)| x == *e))
}

fn load_package(bytes: &[u8]) -> Result<Loaded, LoadError> {
    let broken = |e: &dyn std::fmt::Display| LoadError::Broken(e.to_string());
    let archive = Archive::open(bytes).map_err(|e| broken(&e))?;
    let names = entry_names(&archive);
    let read = |n: &str| -> Option<Vec<u8>> {
        let i = names.iter().position(|x| x.eq_ignore_ascii_case(n))?;
        archive.extract(bytes, &archive.entries[i], MAX_PART).ok()
    };
    let mimetype = read("mimetype").map(|m| String::from_utf8_lossy(&m).trim().to_string()).unwrap_or_default();
    let kind = match package_kind(&names, &mimetype) {
        Some(k) => k?,
        // an archive of files inside an archive (batch::expand unpacks the outer one)
        None => return Err(LoadError::NestedZip),
    };
    // the XML parts (body, styles, numbering, notes, headers, relationships), not the pictures
    let wanted = |n: &str| {
        let l = n.to_ascii_lowercase();
        l.ends_with(".xml") || l.ends_with(".rels") || l.ends_with(".hpf") || l == "mimetype"
    };
    let mut unpacked = Vec::new();
    let mut total = 0usize;
    for (i, e) in archive.entries.iter().enumerate() {
        if e.is_dir() || !wanted(&names[i]) {
            continue;
        }
        if e.is_encrypted() {
            return Err(LoadError::Encrypted);
        }
        let data = archive.extract(bytes, e, MAX_PART).map_err(|e| match e {
            zipkit::Error::Limit(_) => LoadError::TooBig,
            e => broken(&e),
        })?;
        total += data.len();
        if total > MAX_PART {
            return Err(LoadError::TooBig);
        }
        unpacked.push((names[i].clone(), data));
    }
    let part = |name: &str| unpacked.iter().find(|(n, _)| n == name).map_or(&[][..], |(_, d)| d);
    if contains(part("META-INF/manifest.xml"), b"encryption-data") {
        // OpenDocument and HWPX lock their parts one by one, and say so here
        return Err(LoadError::Encrypted);
    }
    // a web page or another document put in whole, which Word takes apart when it saves
    let chunks = part("word/_rels/document.xml.rels").windows(9).filter(|w| *w == b"/aFChunk\"").count();
    let parts: doctext::Parts = unpacked.iter().map(|(n, d)| (n.as_str(), d.as_slice())).collect();
    let opts = doctext::Options { revisions: doctext::Revisions::Accept, ..doctext::Options::default() };
    let doc = doctext::extract_with(&parts, kind, &opts).map_err(|e| broken(&e))?;
    let mut warnings = Vec::new();
    if doc.has_revisions {
        warnings.push(String::from("변경 추적 내용이 남아 있어, 받아들인 뒤의 글로 비교했어요."));
    }
    let format = match kind {
        doctext::Kind::Docx => Format::Docx,
        doctext::Kind::Hwpx => Format::Hwpx,
        _ => Format::Odt,
    };
    let pictures = names.iter().filter(|n| is_picture(n)).count();
    let text = text_of(&doc);
    if chunks > 0 && !text.contains(char::is_alphanumeric) {
        return Err(LoadError::Packed);
    }
    let unread = (chunks > 0).then(|| {
        format!("다른 문서를 통째로 끼워 넣은 {chunks}곳은 읽지 못했어요. 워드에서 열어 다시 저장하면 읽을 수 있어요.")
    });
    Ok(Loaded {
        format,
        text,
        headers: margins(&doc.blocks, NoteKind::Header),
        footers: margins(&doc.blocks, NoteKind::Footer),
        encoding: None,
        warnings,
        unread,
        pictures,
    })
}

fn hwp_blocks(blocks: &[hwp5read::Block], out: &mut Vec<Block>) {
    for b in blocks {
        match b {
            hwp5read::Block::Para(p) => out.push(Block::Para(Para {
                style_level: p.style_level,
                list_label: p.list_label.clone(),
                text: p.text.clone(),
                ..Para::default()
            })),
            hwp5read::Block::Table(t) => {
                // the caption is a paragraph of its own, before the table
                hwp_blocks(&t.caption, out);
                out.push(Block::Table(Table { rows: t.rows.clone() }));
            }
            hwp5read::Block::Note(n) => {
                let mut blocks = Vec::new();
                hwp_blocks(&n.blocks, &mut blocks);
                let kind = match n.kind {
                    hwp5read::NoteKind::Footnote => NoteKind::Footnote,
                    hwp5read::NoteKind::Endnote => NoteKind::Endnote,
                };
                out.push(Block::Note(doctext::Note { kind, label: n.label.clone(), blocks }));
            }
            hwp5read::Block::HeaderFooter(h) => {
                let mut blocks = Vec::new();
                hwp_blocks(&h.blocks, &mut blocks);
                let kind = match h.kind {
                    hwp5read::MarginKind::Header => NoteKind::Header,
                    hwp5read::MarginKind::Footer => NoteKind::Footer,
                };
                out.push(Block::Note(doctext::Note { kind, label: String::new(), blocks }));
            }
            hwp5read::Block::Image(_) => {}
        }
    }
}

fn from_pdf(r: crate::pdf::Read) -> Loaded {
    let mut unread = Vec::new();
    let mut pages = |list: &[usize], what: &str| {
        if !list.is_empty() {
            let first: Vec<String> = list.iter().take(5).map(|n| n.to_string()).collect();
            let more = if list.len() > 5 { " 등" } else { "" };
            unread.push(format!("{}쪽 가운데 {}쪽은 {what}({}쪽째{more}).", r.pages, list.len(), first.join(", ")));
        }
    };
    pages(&r.scanned, "그림(스캔한 종이나 사진)이라 글자를 읽지 못했어요");
    pages(&r.cut, "내용이 손상됐거나 너무 커서 끝까지 읽지 못했어요");
    let mut warnings = Vec::new();
    if r.running > 0 {
        warnings.push(format!("쪽마다 되풀이되는 머리말·꼬리말·쪽 번호 {}줄은 빼고 읽었어요.", r.running));
    }
    let all = r.letters + r.unmapped;
    if r.unmapped * 20 >= all && r.unmapped > 0 {
        unread.push(format!("글자 {all}자 가운데 {}자는 글꼴에 글자 정보가 없어 읽지 못했어요.", r.unmapped));
    } else if r.unmapped > 0 {
        // the bullets of a list, a few signs
        warnings.push(format!(
            "PDF에 글자로 바꿀 수 없는 글자 {}개가 있어 빼고 비교했어요(글꼴에 글자 정보가 없음).",
            r.unmapped
        ));
    }
    Loaded {
        format: Format::Pdf,
        text: text_of(&r.doc),
        headers: r.headers,
        footers: r.footers,
        encoding: None,
        warnings,
        unread: (!unread.is_empty()).then(|| unread.join(" ")),
        pictures: r.pictures,
    }
}

fn from_hwp(d: hwp5read::Document) -> Result<Loaded, LoadError> {
    let mut blocks = Vec::new();
    hwp_blocks(&d.blocks, &mut blocks);
    let (mut unread, mut warnings) = (Vec::new(), Vec::new());
    for w in &d.warnings {
        match w.code {
            "damaged" => unread.push(String::from("파일 일부가 손상되어 읽을 수 있는 데까지만 읽었어요.")),
            "missing_section" => unread.push(format!("본문 구역 {}개가 파일에 없어요.", w.count)),
            "deep_nesting" => unread.push(format!("너무 깊게 겹친 표나 글상자 {}개는 읽지 못했어요.", w.count)),
            _ => warnings.push(w.message.clone()),
        }
    }
    let (headers, footers) = (margins(&blocks, NoteKind::Header), margins(&blocks, NoteKind::Footer));
    let text = text_of(&Doc { blocks, ..Doc::default() });
    if !unread.is_empty() && !text.contains(char::is_alphanumeric) {
        return Err(LoadError::Broken(unread.join(" ")));
    }
    Ok(Loaded {
        format: Format::Hwp,
        text,
        headers,
        footers,
        encoding: None,
        warnings,
        unread: (!unread.is_empty()).then(|| unread.join(" ")),
        pictures: d.stats.images,
    })
}
