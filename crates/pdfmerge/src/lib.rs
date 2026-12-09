//! # pdfmerge
//!
//! Merge and split PDF files without uploading them anywhere: the engine of
//! the 안올림 "PDF 합치기·나누기" app and its command line.
//!
//! The model is the app's: a list of page cards, each `(file, page, extra
//! turn)`. [`merge`] writes the list as one PDF; [`split`] cuts the list into
//! parts (every *n* pages, by ranges, or one page each) and returns a ZIP of
//! PDFs. Page ranges are typed the way people type them: `1-3, 5, 8-`.
//!
//! The PDF work (reading cross-reference data, walking the page tree, writing
//! only the objects the kept pages reach) is the `pdfpages` engine's
//! contract; until that crate merges, [`engine`] stands in for it.
#![deny(unsafe_code)]

pub mod engine;
pub mod json;
#[cfg(target_arch = "wasm32")]
pub mod wasm;

pub use engine::{Doc, PageInfo};
use zipkit::write::{FileOptions, Method, Writer, dos_datetime};

/// One page card: which file, which page (0-based), and how much to turn it
/// clockwise on top of its own rotation (a multiple of 90, may be negative).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Pick {
    /// Index into the file list.
    pub file: usize,
    /// 0-based page index in that file.
    pub page: usize,
    /// Extra clockwise turn in degrees.
    pub rotate: i32,
}

/// What went wrong.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Error {
    /// File `file` (0-based) could not be read.
    Pdf {
        /// Index into the file list.
        file: usize,
        /// Why.
        err: engine::Error,
    },
    /// A page range did not parse or names a page that does not exist.
    Range(RangeError),
    /// Nothing to write, a pick out of range, a bad option.
    Usage(String),
}

impl Error {
    /// A stable id: the engine's (`encrypted`, `not-pdf`, `damaged`, `too-large`), `range-*`, or `usage`.
    pub fn code(&self) -> String {
        match self {
            Error::Pdf { err, .. } => err.code().into(),
            Error::Range(r) => format!("range-{}", r.code()),
            Error::Usage(_) => "usage".into(),
        }
    }
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Error::Pdf { file, err } => write!(f, "file {}: {err}", file + 1),
            Error::Range(r) => write!(f, "{r}"),
            Error::Usage(s) => f.write_str(s),
        }
    }
}

impl std::error::Error for Error {}

impl From<RangeError> for Error {
    fn from(r: RangeError) -> Self {
        Error::Range(r)
    }
}

// ------------------------------------------------------------------ ranges

/// A page list that does not parse or does not fit the document.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RangeError {
    /// Nothing was typed where something is needed.
    Empty,
    /// Something that is not a number, dash or comma (the text is the piece).
    Syntax(String),
    /// Page 0 (pages count from 1).
    Zero,
    /// A page past the end: `(page, page count)`.
    Past(usize, usize),
}

impl RangeError {
    /// `empty`, `syntax`, `zero`, `past`.
    pub fn code(&self) -> &'static str {
        match self {
            RangeError::Empty => "empty",
            RangeError::Syntax(_) => "syntax",
            RangeError::Zero => "zero",
            RangeError::Past(..) => "past",
        }
    }
}

impl std::fmt::Display for RangeError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            RangeError::Empty => f.write_str("no pages given"),
            RangeError::Syntax(s) => {
                write!(f, "cannot read page range {s:?} (write it like 1-3, 5, 8-)")
            }
            RangeError::Zero => f.write_str("pages count from 1"),
            RangeError::Past(p, n) => write!(f, "page {p} does not exist (there are {n} pages)"),
        }
    }
}

/// Fold what people type into ASCII: full-width digits, `~` and dashes,
/// full-width or ideographic commas; drop a trailing `쪽`, `p`, `페이지`.
fn normalize_ranges(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '０'..='９' => out.push(char::from(b'0' + (c as u32 - '０' as u32) as u8)),
            '~' | '～' | '–' | '—' | '－' | '‐' | '−' => out.push('-'),
            '，' | '、' | '·' | ';' | '；' => out.push(','),
            _ => out.push(c),
        }
    }
    let mut cleaned = String::with_capacity(out.len());
    for piece in out.split(',') {
        if !cleaned.is_empty() {
            cleaned.push(',');
        }
        let t = piece.trim();
        let t = t
            .strip_suffix("페이지")
            .or_else(|| t.strip_suffix('쪽'))
            .or_else(|| t.strip_suffix(['p', 'P']))
            .unwrap_or(t);
        cleaned.push_str(t.replace("쪽", "").replace("페이지", "").trim());
    }
    cleaned
}

/// Parse a page list such as `1-3, 5, 8-` against a document of `count`
/// pages. Each comma-separated item (or space-separated number) is one group;
/// `a-b` runs from a to b (backwards if b < a), `a-` to the last page, `-b`
/// from the first. Returns 0-based indices per group.
pub fn parse_ranges(spec: &str, count: usize) -> Result<Vec<Vec<usize>>, RangeError> {
    let s = normalize_ranges(spec);
    let mut groups = Vec::new();
    let num = |t: &str, whole: &str| -> Result<usize, RangeError> {
        if t.is_empty() || !t.bytes().all(|c| c.is_ascii_digit()) {
            return Err(RangeError::Syntax(whole.to_string()));
        }
        let v: usize = t.parse().map_err(|_| RangeError::Past(usize::MAX, count))?;
        if v == 0 {
            return Err(RangeError::Zero);
        }
        if v > count {
            return Err(RangeError::Past(v, count));
        }
        Ok(v)
    };
    for item in s.split(',') {
        let item = item.trim();
        if item.is_empty() {
            continue;
        }
        if let Some((a, b)) = item.split_once('-') {
            let (a, b) = (a.trim(), b.trim());
            if b.contains('-') {
                return Err(RangeError::Syntax(item.to_string()));
            }
            let lo = if a.is_empty() { 1 } else { num(a, item)? };
            let hi = if b.is_empty() {
                if count == 0 {
                    return Err(RangeError::Past(lo, 0));
                }
                count
            } else {
                num(b, item)?
            };
            if lo <= hi {
                groups.push((lo - 1..hi).collect());
            } else {
                groups.push((hi - 1..lo).rev().collect());
            }
        } else {
            for t in item.split_whitespace() {
                groups.push(vec![num(t, item)? - 1]);
            }
        }
    }
    Ok(groups)
}

/// The pages a list selects, in the order typed (empty text = every page).
pub fn select(spec: &str, count: usize) -> Result<Vec<usize>, RangeError> {
    if normalize_ranges(spec).replace(',', "").trim().is_empty() {
        return Ok((0..count).collect());
    }
    Ok(parse_ranges(spec, count)?.concat())
}

// ------------------------------------------------------------------ files

/// What a file holds, for the page cards.
#[derive(Clone, Debug, PartialEq)]
pub struct FileInfo {
    /// One entry per page.
    pub pages: Vec<PageInfo>,
    /// PDF version, such as `1.7`.
    pub version: String,
    /// The cross-reference data was damaged and the file was read by scanning.
    pub recovered: bool,
}

/// Read a file's pages (size and rotation of each).
pub fn info(pdf: &[u8]) -> Result<FileInfo, engine::Error> {
    let d = Doc::open(pdf)?;
    Ok(FileInfo {
        pages: (0..d.page_count()).map(|i| d.page_info(i)).collect(),
        version: d.version().into(),
        recovered: d.recovered(),
    })
}

/// The files the picks use, opened once each (dense, in first-use order).
struct Opened {
    docs: Vec<Doc>,
    at: Vec<usize>,
}

fn open_all(files: &[&[u8]], picks: &[Pick]) -> Result<Opened, Error> {
    let mut o = Opened {
        docs: Vec::new(),
        at: vec![usize::MAX; files.len()],
    };
    for p in picks {
        if p.file >= files.len() {
            return Err(Error::Usage(format!(
                "pick names file {} but there are {}",
                p.file + 1,
                files.len()
            )));
        }
        if o.at[p.file] == usize::MAX {
            o.at[p.file] = o.docs.len();
            o.docs
                .push(Doc::open(files[p.file]).map_err(|err| Error::Pdf { file: p.file, err })?);
        }
        let n = o.docs[o.at[p.file]].page_count();
        if p.page >= n {
            return Err(Error::Usage(format!(
                "pick names page {} of file {}, which has {n}",
                p.page + 1,
                p.file + 1
            )));
        }
        if p.rotate % 90 != 0 {
            return Err(Error::Usage(format!(
                "rotation {} is not a multiple of 90",
                p.rotate
            )));
        }
    }
    Ok(o)
}

fn assemble(o: &Opened, picks: &[Pick]) -> Result<Vec<u8>, Error> {
    let list: Vec<(usize, usize, i32)> = picks
        .iter()
        .map(|p| (o.at[p.file], p.page, p.rotate))
        .collect();
    engine::assemble(&o.docs, &list).map_err(|e| Error::Usage(e.to_string()))
}

/// Every page of every file, in order, unturned (the cards right after a drop).
pub fn all_pages(files: &[&[u8]]) -> Result<Vec<Pick>, Error> {
    let mut picks = Vec::new();
    for (i, f) in files.iter().enumerate() {
        let d = Doc::open(f).map_err(|err| Error::Pdf { file: i, err })?;
        picks.extend((0..d.page_count()).map(|page| Pick {
            file: i,
            page,
            rotate: 0,
        }));
    }
    Ok(picks)
}

/// Write the cards as one PDF.
pub fn merge(files: &[&[u8]], picks: &[Pick]) -> Result<Vec<u8>, Error> {
    if picks.is_empty() {
        return Err(Error::Usage("no pages to merge".into()));
    }
    let docs = open_all(files, picks)?;
    assemble(&docs, picks)
}

/// How to cut the card list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SplitBy {
    /// Parts of `n` pages (the last may be shorter).
    Every(usize),
    /// One part per item of a page list such as `1-3, 4-6, 7-` (positions in the card list).
    Ranges(String),
    /// One page per part.
    Single,
}

/// The parts a split makes, as 0-based positions in the card list.
pub fn split_parts(count: usize, how: &SplitBy) -> Result<Vec<Vec<usize>>, Error> {
    match how {
        SplitBy::Every(0) => Err(Error::Usage("split size must be at least 1".into())),
        SplitBy::Every(n) => Ok((0..count)
            .collect::<Vec<_>>()
            .chunks(*n)
            .map(<[usize]>::to_vec)
            .collect()),
        SplitBy::Single => Ok((0..count).map(|i| vec![i]).collect()),
        SplitBy::Ranges(s) => {
            let g = parse_ranges(s, count)?;
            if g.is_empty() {
                return Err(RangeError::Empty.into());
            }
            Ok(g)
        }
    }
}

/// One file of a split.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Part {
    /// Name inside the ZIP, such as `계약서 (1-3쪽).pdf`.
    pub name: String,
    /// 1-based positions in the card list.
    pub positions: Vec<usize>,
    /// The PDF.
    pub pdf: Vec<u8>,
}

/// A file name stem that every system accepts: no folder, no `.pdf`, none of
/// `\ / : * ? " < > |` or control characters, at most 80 characters.
pub fn clean_base(name: &str) -> String {
    let leaf = name.rsplit(['/', '\\']).next().unwrap_or(name);
    let stem = match leaf.len().checked_sub(4) {
        Some(i) if i > 0 && leaf.is_char_boundary(i) && leaf[i..].eq_ignore_ascii_case(".pdf") => {
            &leaf[..i]
        }
        _ => leaf,
    };
    let mut s: String = stem
        .chars()
        .map(|c| {
            if c.is_control() || "\\/:*?\"<>|".contains(c) {
                '_'
            } else {
                c
            }
        })
        .take(80)
        .collect();
    s = s.trim().trim_end_matches('.').to_string();
    if s.is_empty() {
        s = "문서".into();
    }
    s
}

fn span(pos: &[usize]) -> String {
    let (a, b) = (pos[0] + 1, pos[pos.len() - 1] + 1);
    let run = pos.windows(2).all(|w| w[1] == w[0] + 1) || pos.windows(2).all(|w| w[1] + 1 == w[0]);
    if pos.len() == 1 {
        format!("{a}")
    } else if run {
        format!("{a}-{b}")
    } else {
        pos.iter()
            .map(|p| (p + 1).to_string())
            .collect::<Vec<_>>()
            .join(",")
    }
}

/// The file names the parts get: `<base> (1-3쪽).pdf`, numbered when two parts
/// cover the same pages.
pub fn part_names(base: &str, parts: &[Vec<usize>]) -> Vec<String> {
    let base = clean_base(base);
    let mut used = std::collections::HashSet::new();
    parts
        .iter()
        .map(|pos| {
            let mut name = format!("{base} ({}쪽).pdf", span(pos));
            let mut k = 2;
            while !used.insert(name.clone()) {
                name = format!("{base} ({}쪽) ({k}).pdf", span(pos));
                k += 1;
            }
            name
        })
        .collect()
}

/// Cut the cards into parts and write each as a PDF named after `base`.
pub fn split(
    files: &[&[u8]],
    picks: &[Pick],
    how: &SplitBy,
    base: &str,
) -> Result<Vec<Part>, Error> {
    if picks.is_empty() {
        return Err(Error::Usage("no pages to split".into()));
    }
    let docs = open_all(files, picks)?;
    let cut = split_parts(picks.len(), how)?;
    let names = part_names(base, &cut);
    let mut parts = Vec::with_capacity(cut.len());
    for (pos, name) in cut.into_iter().zip(names) {
        let chosen: Vec<Pick> = pos.iter().map(|&i| picks[i]).collect();
        let pdf = assemble(&docs, &chosen)?;
        parts.push(Part {
            name,
            positions: pos.iter().map(|p| p + 1).collect(),
            pdf,
        });
    }
    Ok(parts)
}

/// Pack split parts into a ZIP with UTF-8 names. `wall_clock` stamps the
/// members (Unix-style seconds of the local wall-clock time, as ZIP's MS-DOS
/// times are local; `None` gives 1980-01-01). No UTC extra field is written,
/// so every reader shows the same time.
pub fn zip_parts(parts: &[Part], wall_clock: Option<u64>) -> Vec<u8> {
    let mut w = Writer::new();
    let (t, d) = wall_clock.map(dos_datetime).unwrap_or((0, (1 << 5) | 1));
    let fo = FileOptions {
        method: Method::Auto(1),
        utf8: true,
        dos_time: t,
        dos_date: d,
        mtime: None,
        unix_mode: None,
        comment: Vec::new(),
    };
    for p in parts {
        // names are unique and small; adding cannot fail
        let _ = w.add_file(p.name.as_bytes(), &p.pdf, &fo);
    }
    w.finish(b"")
}

/// The name the merged file gets: `계약서.pdf` alone, `계약서 외 2개.pdf` for several files.
pub fn merged_name(names: &[&str], picks: &[Pick]) -> String {
    let mut files: Vec<usize> = picks.iter().map(|p| p.file).collect();
    files.sort_unstable();
    files.dedup();
    let first = picks.first().map_or(0, |p| p.file);
    let base = clean_base(names.get(first).copied().unwrap_or("문서"));
    if files.len() <= 1 {
        format!("{base} (편집).pdf")
    } else {
        format!("{base} 외 {}개 (합침).pdf", files.len() - 1)
    }
}
