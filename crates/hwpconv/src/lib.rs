//! # hwpconv
//!
//! Hangul word processor documents (`.hwp`, HWP 5.0) to HWPX, Word (`.docx`),
//! Markdown, plain text and a zip of their pictures, with a report of what was
//! kept, approximated and left out. A product bundle of the workspace engines:
//! `hwp5read` reads the file (its compound file reader and inflate too),
//! `docxwrite` and `hwpxwrite` write the documents, `zipkit` packs them.
//!
//! ```no_run
//! let bytes = std::fs::read("보도자료.hwp").unwrap();
//! match hwpconv::open(&bytes) {
//!     Ok(doc) => {
//!         let (hwpx, report) = hwpconv::convert(&doc, "보도자료", hwpconv::Format::Hwpx);
//!         std::fs::write("보도자료.hwpx", hwpx).unwrap();
//!         println!("{}", report.summary());
//!     }
//!     // password, distribution (배포용) and DRM documents are refused, with a reason
//!     Err(e) => eprintln!("{}", e.message()),
//! }
//! ```
//!
//! What is kept: paragraphs with alignment and numbers or bullets (as text),
//! runs with bold, italic, underline, strikeout, super/subscript, size and
//! font; tables with merged cells and the paragraphs, pictures and tables
//! inside cells; captions; pictures stored in the file; footnotes and endnotes
//! (after the paragraph that refers to them); headers and footers (where their
//! control sits); the text of text boxes. Approximated: page layout (margins,
//! columns, page breaks), line and paragraph spacing, table column widths.
//! Left out: equations, OLE objects, charts, text art, drawn shapes, colours.
#![deny(unsafe_code)]

extern crate alloc;

pub mod md;
pub mod model;
pub mod preview;
pub mod report;
#[cfg(target_arch = "wasm32")]
mod wasm;

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

pub use docxwrite::image::Format as PictureFormat;
pub use hwp5read::Error;
pub use report::Report;

/// Largest decoded size of one picture (the reader's per-stream limit).
pub const MAX_PICTURE: usize = 64 << 20;

/// What to make.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Format {
    /// Hangul HWPX (`.hwpx`).
    Hwpx,
    /// Word (`.docx`).
    Docx,
    /// Markdown (`.md`), pictures linked as `그림/<name>`.
    Markdown,
    /// Plain text (`.txt`, UTF-8, `\n` line ends): hwp5read's reading order.
    Text,
    /// The pictures stored in the file, as `그림/<name>` in a `.zip`.
    Pictures,
}

impl Format {
    /// Name used by the command line and the page: `hwpx`, `docx`, `md`, `txt`, `images`.
    pub fn name(self) -> &'static str {
        match self {
            Format::Hwpx => "hwpx",
            Format::Docx => "docx",
            Format::Markdown => "md",
            Format::Text => "txt",
            Format::Pictures => "images",
        }
    }

    pub fn from_name(s: &str) -> Option<Format> {
        Some(match s {
            "hwpx" => Format::Hwpx,
            "docx" => Format::Docx,
            "md" | "markdown" => Format::Markdown,
            "txt" | "text" => Format::Text,
            "images" | "pictures" => Format::Pictures,
            _ => return None,
        })
    }

    /// The output file name for a document stem.
    pub fn file_name(self, stem: &str) -> String {
        match self {
            Format::Pictures => format!("{stem}-그림.zip"),
            f => format!("{stem}.{}", f.name()),
        }
    }
}

/// One picture stored in the file (`BinData/BIN0001.png`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Picture {
    /// BinData id, from 1.
    pub id: u16,
    /// Stream name, e.g. `BIN0001.png`.
    pub name: String,
    /// The bytes, decompressed.
    pub data: Vec<u8>,
    /// What the bytes are; `None` for a format the writers do not take (or damage).
    pub format: Option<PictureFormat>,
}

/// The pictures of a document, by BinData id.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Pictures(pub Vec<Picture>);

impl Pictures {
    pub fn get(&self, id: u16) -> Option<&Picture> {
        self.0.iter().find(|p| p.id == id)
    }
}

/// An opened `.hwp` file: what hwp5read read, and the stored pictures.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Opened {
    pub doc: hwp5read::Document,
    pub pictures: Pictures,
}

/// Open a `.hwp` file. Password, distribution (배포용) and DRM documents are
/// [`Error::Encrypted`], [`Error::Distribution`], [`Error::Drm`]; HWP 3 and
/// HWPX files are recognised and refused too.
pub fn open(file: &[u8]) -> Result<Opened, Error> {
    if file.starts_with(b"HWP Document File V3") {
        return Err(Error::Hwp3);
    }
    if file.starts_with(b"PK\x03\x04") {
        // HWPX starts with its stored `mimetype` entry; any other zip (.docx, ...) is not .hwp
        let head = &file[..file.len().min(128)];
        let hwpx = head.windows(19).any(|w| w == b"application/hwp+zip");
        return Err(if hwpx { Error::Hwpx } else { Error::NotHwp });
    }
    if !hwp5read::cfb::is_cfb(file) {
        return Err(Error::NotHwp);
    }
    let streams = hwp5read::cfb::read_streams(file).map_err(Error::Cfb)?;
    let lookup = |name: &str| -> Option<&[u8]> {
        match streams.binary_search_by(|(n, _)| n.as_str().cmp(name)) {
            Ok(i) => Some(streams[i].1.as_slice()),
            // compound file names compare without case
            Err(_) => streams
                .iter()
                .find(|(n, _)| n.eq_ignore_ascii_case(name))
                .map(|(_, d)| d.as_slice()),
        }
    };
    let doc = hwp5read::open(&lookup)?;
    let mut pictures = Vec::new();
    for (id, name) in &doc.info.bin_data {
        let Some(raw) = lookup(&format!("BinData/{name}")) else {
            continue;
        };
        let (data, format) = decode_picture(raw);
        pictures.push(Picture {
            id: *id,
            name: name.clone(),
            data,
            format,
        });
    }
    Ok(Opened {
        doc,
        pictures: Pictures(pictures),
    })
}

/// A BinData stream's bytes: as stored when they already are a picture, else
/// inflated (한글 compresses BinData in compressed documents).
pub fn decode_picture(raw: &[u8]) -> (Vec<u8>, Option<PictureFormat>) {
    if let Some(f) = PictureFormat::sniff(raw) {
        return (raw.to_vec(), Some(f));
    }
    match hwp5read::inflate::inflate(raw, MAX_PICTURE) {
        Ok(d) => {
            let f = PictureFormat::sniff(&d);
            (d, f)
        }
        Err(_) => (raw.to_vec(), None),
    }
}

/// True for the refusals that mean "the author locked this document".
pub fn locked(e: &Error) -> bool {
    matches!(e, Error::Encrypted | Error::Distribution | Error::Drm)
}

/// A file name's stem: the last path part without `.hwp`, characters that do
/// not belong in file names replaced; `문서` when nothing is left.
pub fn stem(name: &str) -> String {
    let base = name.rsplit(['/', '\\']).next().unwrap_or(name);
    let base = match base.rfind('.') {
        Some(i) if i > 0 && base[i + 1..].eq_ignore_ascii_case("hwp") => &base[..i],
        _ => base,
    };
    let mut s: String = base
        .chars()
        .map(|c| {
            if c.is_control() || matches!(c, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|') {
                '_'
            } else {
                c
            }
        })
        .collect();
    let t = s.trim().trim_end_matches('.').trim();
    s = String::from(t);
    if s.is_empty() {
        s = String::from("문서");
    }
    if s.chars().count() > 120 {
        s = s.chars().take(120).collect();
    }
    s
}

/// Writer options for `.docx`: 10 pt body, single-ish spacing like 한글's 160 %, no
/// space after paragraphs (한글 documents carry their spacing as empty lines).
pub fn docx_options() -> docxwrite::Options {
    let mut o = docxwrite::Options::basic();
    o.line_spacing = 120;
    o.para_after = 0;
    o.link_urls = false;
    o
}

/// Writer options for `.hwpx`: 한글's defaults (함초롬바탕 10 pt, 160 %).
pub fn hwpx_options() -> hwpxwrite::Options {
    let mut o = hwpxwrite::Options::basic();
    o.link_urls = false;
    o
}

/// Pack files with zipkit: deflated unless marked stored (HWPX's `mimetype`)
/// or already compressed (pictures), UTF-8 names, fixed 1980-01-01 time.
pub fn pack<'a>(files: impl IntoIterator<Item = (&'a str, &'a [u8], bool)>) -> Vec<u8> {
    use zipkit::write::{FileOptions, Method, Writer};
    let mut w = Writer::new();
    for (name, data, compress) in files {
        let opt = FileOptions {
            method: if compress {
                Method::Auto(6)
            } else {
                Method::Stored
            },
            utf8: !name.is_ascii(),
            ..FileOptions::default()
        };
        // sizes are far below the ZIP limits: add_file cannot fail here
        let _ = w.add_file(name.as_bytes(), data, &opt);
    }
    w.finish(b"")
}

/// The pictures as `(그림/<name>, bytes)`, those in a picture format only.
pub fn picture_files(o: &Opened) -> Vec<(String, &[u8])> {
    o.pictures
        .0
        .iter()
        .filter(|p| p.format.is_some())
        .map(|p| (format!("그림/{}", p.name), p.data.as_slice()))
        .collect()
}

/// Convert an opened document; also returns the report. `stem` is the
/// document title (the file name without `.hwp`).
pub fn convert(o: &Opened, stem: &str, f: Format) -> (Vec<u8>, Report) {
    let (model, tally) = model::build(&o.doc, &o.pictures, stem);
    let bytes = match f {
        Format::Docx => {
            let parts = docxwrite::write(&model, &docx_options());
            pack(
                parts
                    .iter()
                    .map(|p| (p.name.as_str(), p.data.as_slice(), p.compress)),
            )
        }
        Format::Hwpx => {
            let parts = hwpxwrite::write(&model::to_hwpx(&model), &hwpx_options());
            pack(
                parts
                    .iter()
                    .map(|p| (p.name.as_str(), p.data.as_slice(), p.compress)),
            )
        }
        Format::Markdown => md::markdown(&o.doc, &o.pictures).into_bytes(),
        Format::Text => hwp5read::plain(&o.doc).into_bytes(),
        Format::Pictures => {
            let files = picture_files(o);
            pack(files.iter().map(|(n, d)| (n.as_str(), *d, true)))
        }
    };
    (bytes, report::report(o, &tally))
}

/// The report alone (it needs the model's counts, so the model is built).
pub fn report_of(o: &Opened, stem: &str) -> Report {
    let (_, tally) = model::build(&o.doc, &o.pictures, stem);
    report::report(o, &tally)
}

/// Many files in one zip: for each `(file name, bytes)`, the converted file
/// (Markdown with its pictures beside it in `<stem>/`, pictures under
/// `<stem>/그림/`), and for each file that could not be read the reason.
/// Returns the zip and, per input, `Ok(name in the zip)` or the error.
pub fn bundle(inputs: &[(String, Vec<u8>)], f: Format) -> (Vec<u8>, Vec<Result<String, Error>>) {
    let mut files: Vec<(String, Vec<u8>, bool)> = Vec::new();
    let mut outcome = Vec::new();
    let mut used: Vec<String> = Vec::new();
    for (name, bytes) in inputs {
        let o = match open(bytes) {
            Ok(o) => o,
            Err(e) => {
                outcome.push(Err(e));
                continue;
            }
        };
        // a stem not used yet: 보고서, 보고서 (2), ...
        let base = stem(name);
        let mut s = base.clone();
        let mut k = 1;
        while used.iter().any(|u| u == &s) {
            k += 1;
            s = format!("{base} ({k})");
        }
        used.push(s.clone());
        match f {
            Format::Pictures => {
                let pics = picture_files(&o);
                for (n, d) in pics {
                    files.push((format!("{s}/{n}"), d.to_vec(), true));
                }
                outcome.push(Ok(format!("{s}/그림/")));
            }
            Format::Markdown => {
                let (b, _) = convert(&o, &s, f);
                let pics = picture_files(&o);
                let entry = if pics.is_empty() {
                    format!("{s}.md")
                } else {
                    format!("{s}/{s}.md")
                };
                files.push((entry.clone(), b, true));
                for (n, d) in pics {
                    files.push((format!("{s}/{n}"), d.to_vec(), true));
                }
                outcome.push(Ok(entry));
            }
            _ => {
                let (b, _) = convert(&o, &s, f);
                let entry = f.file_name(&s);
                // the outputs are zips already (hwpx, docx): store them
                let compress = matches!(f, Format::Text);
                files.push((entry.clone(), b, compress));
                outcome.push(Ok(entry));
            }
        }
    }
    let zip = pack(files.iter().map(|(n, d, c)| (n.as_str(), d.as_slice(), *c)));
    (zip, outcome)
}

/// `hwpconv <version>` with the engines' versions, for "자세히".
pub fn version() -> String {
    format!(
        "hwpconv {} (hwp5read, docxwrite, hwpxwrite, zipkit)",
        env!("CARGO_PKG_VERSION")
    )
}

/// A JSON string literal (quotes, backslash, control characters, DEL and
/// U+2028/U+2029 escaped).
pub fn json_str(s: &str) -> String {
    let mut o = String::with_capacity(s.len() + 2);
    o.push('"');
    for c in s.chars() {
        match c {
            '"' => o.push_str("\\\""),
            '\\' => o.push_str("\\\\"),
            '\n' => o.push_str("\\n"),
            '\r' => o.push_str("\\r"),
            '\t' => o.push_str("\\t"),
            c if (c as u32) < 0x20 || c == '\u{7f}' || c == '\u{2028}' || c == '\u{2029}' => {
                o.push_str(&format!("\\u{:04x}", c as u32))
            }
            c => o.push(c),
        }
    }
    o.push('"');
    o
}

/// What the page shows for one file, as one JSON object: on success `ok`,
/// the report's fields, the preview HTML and the output names; on failure
/// `ok: false` with the reason (`error`, `error_kind`, `locked`).
pub fn describe(name: &str, file: &[u8]) -> String {
    let s = stem(name);
    let head = format!(
        "\"name\":{},\"stem\":{},\"size\":{}",
        json_str(name),
        json_str(&s),
        file.len()
    );
    match open(file) {
        Err(e) => format!("{{\"ok\":false,{head},{}}}", report::error_fields(&e)),
        Ok(o) => {
            let r = report_of(&o, &s);
            let (html, cut) = preview::preview(&o);
            let mut names = String::new();
            for (i, f) in [
                Format::Hwpx,
                Format::Docx,
                Format::Markdown,
                Format::Text,
                Format::Pictures,
            ]
            .iter()
            .enumerate()
            {
                if i > 0 {
                    names.push(',');
                }
                names.push_str(&format!(
                    "{}:{}",
                    json_str(f.name()),
                    json_str(&f.file_name(&s))
                ));
            }
            format!(
                "{{\"ok\":true,{head},\"engine\":{},\"summary\":{},{},\"outputs\":{{{names}}},\"preview\":{},\"preview_cut\":{cut}}}",
                json_str(&version()),
                json_str(&r.summary()),
                r.json_fields(),
                json_str(&html)
            )
        }
    }
}
