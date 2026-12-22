//! Reading a dropped file or pasted text into a document: what kind of file it is (by its
//! bytes, not its name), unpacking the package with zipkit, text through hanenc, the body
//! through doctext.

use crate::Tracked;
use doctext::{Block, Doc, Note, NoteKind, Para, Table};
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
    /// A PDF file, read by pdftext (paragraphs and ruled tables rebuilt from its lines).
    Pdf,
    /// Text pasted into the page.
    Paste,
}

impl Format {
    pub fn id(self) -> &'static str {
        match self {
            Format::Docx => "docx",
            Format::Hwpx => "hwpx",
            Format::Hwp => "hwp",
            Format::Odt => "odt",
            Format::Txt => "txt",
            Format::Pdf => "pdf",
            Format::Paste => "paste",
        }
    }

    pub fn label_ko(self) -> &'static str {
        match self {
            Format::Docx => "워드 문서",
            Format::Hwpx => "한글 문서(HWPX)",
            Format::Hwp => "한글 문서(HWP)",
            Format::Odt => "ODT 문서",
            Format::Txt => "텍스트 파일",
            Format::Pdf => "PDF",
            Format::Paste => "붙여넣은 글",
        }
    }
}

/// Why a file cannot be compared, in words for the person who dropped it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LoadError {
    /// Hangul 97 and older (HWP 3.0).
    Hwp3,
    /// A Hangul document locked by its author (password, distribution, DRM): hwp5read's
    /// sentence.
    Locked(String),
    /// Old binary Word file (.doc).
    Doc,
    /// A PDF whose pages are pictures (a scan), at most with a stamped line: no text to compare.
    PdfScanned,
    /// A PDF with no text and no pictures.
    PdfEmpty,
    /// A PDF protected with a password.
    PdfLocked,
    /// A PDF that pdfpages cannot read (its reason).
    PdfBroken(String),
    /// An Office file protected with a password.
    Encrypted,
    Spreadsheet,
    Presentation,
    Rtf,
    Image,
    /// A ZIP archive that is not a document.
    Zip,
    /// The package or its XML is damaged.
    Broken(String),
    /// Bytes that are not text.
    Binary,
    /// Over the size limit.
    TooBig,
}

impl LoadError {
    pub fn id(&self) -> &'static str {
        match self {
            LoadError::Hwp3 => "hwp3",
            LoadError::Locked(_) => "locked",
            LoadError::Doc => "doc",
            LoadError::PdfScanned => "pdf-scanned",
            LoadError::PdfEmpty => "pdf-empty",
            LoadError::PdfLocked => "pdf-locked",
            LoadError::PdfBroken(_) => "pdf-broken",
            LoadError::Encrypted => "encrypted",
            LoadError::Spreadsheet => "spreadsheet",
            LoadError::Presentation => "presentation",
            LoadError::Rtf => "rtf",
            LoadError::Image => "image",
            LoadError::Zip => "zip",
            LoadError::Broken(_) => "broken",
            LoadError::Binary => "binary",
            LoadError::TooBig => "too-big",
        }
    }

    /// One or two sentences: what the file is and what to do.
    pub fn message_ko(&self) -> String {
        if let LoadError::Locked(m) = self {
            return m.clone();
        }
        String::from(match self {
            LoadError::Hwp3 => {
                "한글 97 이전에 만든 아주 옛 한글 파일이에요. 한글에서 [파일 → 다른 이름으로 저장하기]를 눌러 'HWPX 문서'나 '한글 문서(.hwp)'로 다시 저장한 뒤 놓아 주세요."
            }
            LoadError::Locked(_) => unreachable!(),
            LoadError::Doc => {
                "옛 워드 파일(.doc)은 아직 읽지 못해요. 워드에서 [파일 → 다른 이름으로 저장]을 눌러 'Word 문서(.docx)'로 저장한 뒤, 그 파일을 놓아 주세요."
            }
            LoadError::PdfScanned => {
                "쪽이 모두 그림인 PDF예요(종이를 스캔하거나 찍은 것). 그림 속 글자는 읽지 못해서 비교하지 않았어요. 원본 문서(한글·워드)나 글자로 저장한 PDF를 놓아 주세요."
            }
            LoadError::PdfEmpty => "글자가 하나도 없는 PDF예요. 다른 파일을 놓아 주세요.",
            LoadError::PdfLocked => {
                "암호가 걸린 PDF예요. PDF를 암호를 넣어 연 뒤 [인쇄 → PDF로 저장] 등으로 암호 없이 저장해서 놓아 주세요."
            }
            LoadError::PdfBroken(_) => {
                "PDF를 읽지 못했어요. 파일이 손상됐을 수 있어요. PDF를 다시 받거나, 원본 문서(한글·워드)를 놓아 주세요."
            }
            LoadError::Encrypted => {
                "암호가 걸린 문서예요. 문서를 연 프로그램에서 암호를 풀고 다시 저장한 뒤 놓아 주세요."
            }
            LoadError::Spreadsheet => "엑셀 같은 표 계산 파일이에요. 이 도구는 워드·한글 문서와 글을 비교해요.",
            LoadError::Presentation => "발표 자료 파일이에요. 이 도구는 워드·한글 문서와 글을 비교해요.",
            LoadError::Rtf => "RTF 문서예요. 워드에서 열어 'Word 문서(.docx)'로 저장한 뒤 놓아 주세요.",
            LoadError::Image => {
                "사진이나 그림 파일이에요. 글자가 담긴 문서(워드, 한글, ODT, PDF, 텍스트)를 놓아 주세요."
            }
            LoadError::Zip => "압축파일이에요. 압축을 풀고 안의 문서를 놓아 주세요.",
            LoadError::Broken(_) => "파일이 손상되어 읽을 수 없어요. 문서를 만든 프로그램에서 다시 저장해 보세요.",
            LoadError::Binary => {
                "글자를 읽을 수 없는 파일이에요. 워드(.docx), 한글(.hwp, .hwpx), ODT, PDF, 텍스트(.txt) 파일을 놓아 주세요."
            }
            LoadError::TooBig => "파일이 너무 커요(풀면 256MB 넘음).",
        })
    }
}

/// A document ready to compare.
#[derive(Clone, Debug)]
pub struct Loaded {
    pub format: Format,
    /// The body; headers and footers moved to the end, each once.
    pub doc: Doc,
    /// Tracked changes in the file (insertions and deletions, each run once).
    pub tracked: usize,
    /// Runs of hidden text (their text is compared).
    pub hidden: usize,
    /// Text encoding of a text file (`utf-8`, `cp949`, ...).
    pub encoding: Option<&'static str>,
    /// What the reader left out (equations, OLE objects, old Hangul kept as private-use
    /// characters), in Korean.
    pub warnings: Vec<String>,
}

const MAX_PART: usize = 256 << 20;

fn contains(hay: &[u8], needle: &[u8]) -> bool {
    !needle.is_empty() && hay.windows(needle.len()).any(|w| w == needle)
}

fn utf16le(s: &str) -> Vec<u8> {
    s.encode_utf16().flat_map(|u| u.to_le_bytes()).collect()
}

/// Lines of text as paragraphs, tab-separated lines as table rows. With `paragraphs_at_blank_lines`, consecutive lines form
/// one paragraph (joined by `\n`) and blank lines separate them: text copied out of a PDF.
pub fn text_doc(text: &str, paragraphs_at_blank_lines: bool) -> Doc {
    let text = text.replace("\r\n", "\n").replace('\r', "\n");
    let mut blocks = Vec::new();
    let para = |t: String| Block::Para(Para { text: t, ..Para::default() });
    if paragraphs_at_blank_lines {
        let mut cur: Vec<&str> = Vec::new();
        for line in text.split('\n') {
            if line.trim().is_empty() {
                if !cur.is_empty() {
                    blocks.push(para(cur.join("\n")));
                    cur.clear();
                }
            } else {
                cur.push(line);
            }
        }
        if !cur.is_empty() {
            blocks.push(para(cur.join("\n")));
        }
    } else {
        // Lines with a tab between words are table rows (what Word, Hangul and Excel put on
        // the clipboard for a table); consecutive ones form one table.
        let mut rows: Vec<Vec<String>> = Vec::new();
        for line in text.split('\n') {
            if line.trim().contains('\t') {
                rows.push(line.trim().split('\t').map(|c| c.trim().to_string()).collect());
                continue;
            }
            if !rows.is_empty() {
                blocks.push(Block::Table(Table { rows: std::mem::take(&mut rows) }));
            }
            blocks.push(para(line.to_string()));
        }
        if !rows.is_empty() {
            blocks.push(Block::Table(Table { rows }));
        }
    }
    Doc { blocks, ..Doc::default() }
}

fn plain(format: Format, doc: Doc, encoding: Option<&'static str>, warnings: Vec<String>) -> Loaded {
    Loaded { format, doc: margins_last(doc), tracked: 0, hidden: 0, encoding, warnings }
}

/// Headers and footers after the body, each distinct one once: formats put them at the start
/// of every section (or of the file), and a page's margin is not part of the running text.
fn margins_last(mut doc: Doc) -> Doc {
    let mut body = Vec::with_capacity(doc.blocks.len());
    let mut margins: Vec<Block> = Vec::new();
    for b in doc.blocks {
        match b {
            Block::Note(n) if matches!(n.kind, NoteKind::Header | NoteKind::Footer) => {
                let text = note_text(&n.blocks);
                let dup = margins
                    .iter()
                    .any(|m| matches!(m, Block::Note(o) if o.kind == n.kind && note_text(&o.blocks) == text));
                if !text.trim().is_empty() && !dup {
                    margins.push(Block::Note(n));
                }
            }
            b => body.push(b),
        }
    }
    // headers first, then footers
    margins.sort_by_key(|m| matches!(m, Block::Note(n) if n.kind == NoteKind::Footer));
    body.extend(margins);
    doc.blocks = body;
    doc
}

/// The text of a note's blocks: paragraphs with their labels, one per line; table rows as
/// tab-separated lines.
pub fn note_text(blocks: &[Block]) -> String {
    let mut lines: Vec<String> = Vec::new();
    for b in blocks {
        match b {
            Block::Para(p) if p.list_label.is_empty() => lines.push(p.text.clone()),
            Block::Para(p) => lines.push(format!("{} {}", p.list_label, p.text.trim_start())),
            Block::Table(t) => lines.extend(t.rows.iter().map(|r| r.join("\t"))),
            Block::Note(n) => lines.push(note_text(&n.blocks)),
        }
    }
    lines.join("\n")
}

/// Runs of marked text of the given kinds, in paragraphs and notes (touching runs count once).
fn count_marks(blocks: &[Block], kinds: &[doctext::MarkKind]) -> usize {
    let mut n = 0;
    for b in blocks {
        match b {
            Block::Para(p) => {
                let mut end = usize::MAX;
                for m in p.marks.iter().filter(|m| kinds.contains(&m.kind)) {
                    if m.start != end {
                        n += 1;
                    }
                    end = m.end;
                }
            }
            Block::Note(note) => n += count_marks(&note.blocks, kinds),
            Block::Table(_) => {}
        }
    }
    n
}

/// Reads a file (`pasted == false`) or pasted UTF-8 text.
pub fn load(bytes: &[u8], pasted: bool, tracked: Tracked, line_breaks: bool) -> Result<Loaded, LoadError> {
    if pasted {
        let text = String::from_utf8_lossy(bytes);
        return Ok(plain(Format::Paste, text_doc(&text, line_breaks), None, Vec::new()));
    }
    let head = &bytes[..bytes.len().min(16)];
    if head.starts_with(b"PK\x03\x04") || head.starts_with(b"PK\x05\x06") {
        return load_zip(bytes, tracked);
    }
    if head.starts_with(b"\xD0\xCF\x11\xE0\xA1\xB1\x1A\xE1") {
        // Compound file: Hangul (HWP 5.0), old Word, or an encrypted OOXML package.
        match hwp5read::open_bytes(bytes) {
            Ok(d) => return Ok(from_hwp(d)),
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
    if contains(&bytes[..bytes.len().min(1024)], b"%PDF-") {
        let r = crate::pdf::read(bytes)?;
        let mut warnings = Vec::new();
        if r.scanned > 0 {
            warnings.push(format!(
                "{}쪽 가운데 {}쪽은 그림(스캔)이라 그림 속 글자는 비교하지 못했어요.",
                r.pages, r.scanned
            ));
        }
        if r.cut > 0 {
            warnings
                .push(format!("{}쪽 가운데 {}쪽은 내용이 손상됐거나 너무 커서 끝까지 읽지 못했어요.", r.pages, r.cut));
        }
        if r.running > 0 {
            warnings.push(format!("쪽마다 되풀이되는 머리말·꼬리말·쪽 번호 {}줄은 빼고 읽었어요.", r.running));
        }
        if r.unmapped > 0 {
            warnings.push(format!(
                "PDF에 글자로 바꿀 수 없는 글자 {}개가 있어 빼고 비교했어요(글꼴에 글자 정보가 없음).",
                r.unmapped
            ));
        }
        return Ok(plain(Format::Pdf, r.doc, None, warnings));
    }
    if bytes.starts_with(b"{\\rtf") {
        return Err(LoadError::Rtf);
    }
    if head.starts_with(b"\x89PNG")
        || head.starts_with(b"\xFF\xD8\xFF")
        || head.starts_with(b"GIF8")
        || head.starts_with(b"BM")
        || (head.starts_with(b"RIFF") && head.get(8..12) == Some(b"WEBP"))
        || head.get(4..12).is_some_and(|h| h.starts_with(b"ftyp"))
    {
        return Err(LoadError::Image);
    }
    let (det, dec) = hanenc::detect::decode_auto(bytes);
    let utf16 = matches!(det.encoding, hanenc::Encoding::Utf16Le | hanenc::Encoding::Utf16Be);
    if !utf16 && bytes.contains(&0) {
        return Err(LoadError::Binary);
    }
    let chars = dec.text.chars().count().max(1);
    let controls = dec.text.chars().filter(|c| c.is_control() && !matches!(c, '\n' | '\r' | '\t' | '\u{c}')).count();
    // A few stray control characters in a short note are still text; a file of them is not.
    if dec.errors * 20 > chars || (controls >= 16 && controls * 20 > chars) {
        return Err(LoadError::Binary);
    }
    Ok(plain(Format::Txt, text_doc(&dec.text, line_breaks), Some(det.encoding.name()), Vec::new()))
}

fn load_zip(bytes: &[u8], tracked: Tracked) -> Result<Loaded, LoadError> {
    let broken = |e: &dyn std::fmt::Display| LoadError::Broken(e.to_string());
    let archive = Archive::open(bytes).map_err(|e| broken(&e))?;
    let names: Vec<String> =
        archive.entries.iter().map(|e| String::from_utf8_lossy(&e.name).trim_start_matches('/').to_string()).collect();
    let has = |n: &str| names.iter().any(|x| x.eq_ignore_ascii_case(n));
    let read = |n: &str| -> Option<Vec<u8>> {
        let i = names.iter().position(|x| x.eq_ignore_ascii_case(n))?;
        archive.extract(bytes, &archive.entries[i], MAX_PART).ok()
    };
    let mimetype = read("mimetype").map(|m| String::from_utf8_lossy(&m).trim().to_string()).unwrap_or_default();
    let docx = has("word/document.xml") || (has("_rels/.rels") && names.iter().any(|n| n.starts_with("word/")));
    let kind = if docx {
        doctext::Kind::Docx
    } else if mimetype == "application/hwp+zip" || has("Contents/content.hpf") || has("Contents/section0.xml") {
        doctext::Kind::Hwpx
    } else if mimetype.starts_with("application/vnd.oasis.opendocument.text") {
        doctext::Kind::Odt
    } else if has("xl/workbook.xml") || mimetype.contains("spreadsheet") {
        return Err(LoadError::Spreadsheet);
    } else if has("ppt/presentation.xml") || mimetype.contains("presentation") {
        return Err(LoadError::Presentation);
    } else if has("content.xml") {
        doctext::Kind::Odt
    } else {
        return Err(LoadError::Zip);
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
    let parts: doctext::Parts = unpacked.iter().map(|(n, d)| (n.as_str(), d.as_slice())).collect();
    let revisions = match tracked {
        Tracked::Accept => doctext::Revisions::Accept,
        Tracked::Reject => doctext::Revisions::Reject,
    };
    let opts = doctext::Options { revisions, ..doctext::Options::default() };
    let doc = doctext::extract_with(&parts, kind, &opts).map_err(|e| broken(&e))?;
    // how many tracked changes: the reading that shows both sides marks each one
    let tracked = if doc.has_revisions {
        let shown = doctext::Options { revisions: doctext::Revisions::Show, ..opts };
        let both = doctext::extract_with(&parts, kind, &shown).map_err(|e| broken(&e))?;
        count_marks(&both.blocks, &[doctext::MarkKind::Inserted, doctext::MarkKind::Deleted]).max(1)
    } else {
        0
    };
    let hidden = if doc.has_hidden { count_marks(&doc.blocks, &[doctext::MarkKind::Hidden]).max(1) } else { 0 };
    let format = match kind {
        doctext::Kind::Docx => Format::Docx,
        doctext::Kind::Hwpx => Format::Hwpx,
        _ => Format::Odt,
    };
    Ok(Loaded { tracked, hidden, ..plain(format, doc, None, Vec::new()) })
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
                out.push(Block::Note(Note { kind, label: n.label.clone(), blocks }));
            }
            hwp5read::Block::HeaderFooter(h) => {
                let mut blocks = Vec::new();
                hwp_blocks(&h.blocks, &mut blocks);
                let kind = match h.kind {
                    hwp5read::MarginKind::Header => NoteKind::Header,
                    hwp5read::MarginKind::Footer => NoteKind::Footer,
                };
                out.push(Block::Note(Note { kind, label: String::new(), blocks }));
            }
            hwp5read::Block::Image(_) => {}
        }
    }
}

fn from_hwp(d: hwp5read::Document) -> Loaded {
    let mut blocks = Vec::new();
    hwp_blocks(&d.blocks, &mut blocks);
    let warnings = d.warnings.iter().map(|w| w.message.clone()).collect();
    plain(Format::Hwp, Doc { blocks, ..Doc::default() }, None, warnings)
}
