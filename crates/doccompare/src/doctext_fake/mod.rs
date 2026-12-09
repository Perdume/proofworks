//! Stand-in for the `doctext` engine (R3-02) until it is merged: the same API contract
//! (`extract(parts, kind) -> Doc { blocks }`, `Block::{Para, Table, Note}`, `plain`), a
//! smaller implementation. When `crates/doctext` lands, `src/input.rs` switches its one
//! `use` line to the real crate and this module goes away.
//!
//! What it reads:
//! - DOCX `word/document.xml`: paragraphs, runs, tabs and breaks, tables (nested tables are
//!   flattened into their cell), text boxes (once: the VML fallback copy is skipped),
//!   automatic numbering from `numbering.xml` (`제%1조`, `%1.`, `①`, `가.`), heading levels
//!   from `styles.xml`, footnotes and endnotes after the paragraph that cites them,
//!   headers and footers at the end, tracked changes (`w:ins`/`w:del`/`w:moveTo`/
//!   `w:moveFrom`) as the accepted or the rejected version, hidden text counted.
//! - HWPX `Contents/section*.xml`: paragraphs, tabs and line breaks, tables, text in shapes,
//!   headers, footers and notes, tracked insertions and deletions; heading levels from the
//!   `개요 N` styles of `Contents/header.xml`. Automatic paragraph numbering is not read.
//! - ODT `content.xml`: `text:p`/`text:h` (outline level), spaces (`text:s`), tabs, line
//!   breaks, tables, notes, list labels written as `text:number`, tracked changes.

pub mod xml;

use std::borrow::Cow;
use std::collections::HashMap;

use xml::{Event, Reader, attr, local};

/// Which reader to use.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Docx,
    Hwpx,
    Odt,
}

/// Tracked changes: read the document as if they were all accepted, or all rejected.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Tracked {
    #[default]
    Accept,
    Reject,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Options {
    pub tracked: Tracked,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NoteKind {
    Footnote,
    Endnote,
    Header,
    Footer,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Block {
    /// A paragraph. `style_level` is 1..=9 for a heading, 0 for body text; `list_label` the
    /// number or bullet in front of it (`제3조`, `1.`, `가.`), empty when none.
    Para { style_level: u8, list_label: String, text: String },
    /// A table, row by row; a cell's paragraphs are joined by `\n`.
    Table { rows: Vec<Vec<String>> },
    Note { kind: NoteKind, text: String },
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Doc {
    pub blocks: Vec<Block>,
    /// Tracked insertions and deletions found (whichever version was read).
    pub tracked_changes: usize,
    /// Runs of hidden text (DOCX `w:vanish`); their text is included.
    pub hidden_runs: usize,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Error {
    /// A part the format needs is missing.
    Missing(&'static str),
    /// The XML could not be read.
    Xml(&'static str),
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Error::Missing(p) => write!(f, "missing part {p}"),
            Error::Xml(e) => write!(f, "XML: {e}"),
        }
    }
}

/// Every part of the package: name (no leading `/`) and bytes.
pub type Parts = [(String, Vec<u8>)];

fn part<'a>(parts: &'a Parts, name: &str) -> Option<&'a [u8]> {
    parts.iter().find(|(n, _)| n.eq_ignore_ascii_case(name)).map(|(_, d)| d.as_slice())
}

fn utf8(b: &[u8]) -> Cow<'_, str> {
    let b = b.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(b);
    String::from_utf8_lossy(b)
}

pub fn extract(parts: &Parts, kind: Kind) -> Result<Doc, Error> {
    extract_with(parts, kind, &Options::default())
}

pub fn extract_with(parts: &Parts, kind: Kind, opts: &Options) -> Result<Doc, Error> {
    match kind {
        Kind::Docx => docx(parts, opts),
        Kind::Hwpx => hwpx(parts, opts),
        Kind::Odt => odt(parts, opts),
    }
}

/// The document as plain text: paragraphs (with their label) one per line, table rows one
/// per line with cells separated by tabs, notes as paragraphs.
pub fn plain(doc: &Doc) -> String {
    let mut out = String::new();
    for b in &doc.blocks {
        match b {
            Block::Para { list_label, text, .. } => {
                if !list_label.is_empty() {
                    out.push_str(list_label);
                    out.push(' ');
                }
                out.push_str(text);
            }
            Block::Table { rows } => {
                let rows: Vec<String> = rows.iter().map(|r| r.join("\t")).collect();
                out.push_str(&rows.join("\n"));
            }
            Block::Note { text, .. } => out.push_str(text),
        }
        out.push('\n');
    }
    out
}

// ---------------------------------------------------------------------------------------
// Building blocks from nested paragraphs, tables, cells and notes.

enum Ctx {
    Para { level: u8, label: String, text: String, after: Vec<Block> },
    Table { rows: Vec<Vec<String>> },
    Cell(String),
    Note(NoteKind, String),
}

#[derive(Default)]
struct Builder {
    blocks: Vec<Block>,
    stack: Vec<Ctx>,
}

fn clean_push(out: &mut String, s: &str) {
    for c in s.chars() {
        match c {
            '\t' | '\n' => out.push(c),
            '\r' => {}
            c if c.is_control() => {}
            c => out.push(c),
        }
    }
}

fn block_text(b: &Block) -> String {
    match b {
        Block::Para { list_label, text, .. } if !list_label.is_empty() => format!("{list_label} {text}"),
        Block::Para { text, .. } | Block::Note { text, .. } => text.clone(),
        Block::Table { rows } => rows.iter().map(|r| r.join(" ")).collect::<Vec<_>>().join("\n"),
    }
}

impl Builder {
    fn para(&mut self) {
        self.stack.push(Ctx::Para { level: 0, label: String::new(), text: String::new(), after: Vec::new() });
    }

    fn in_para(&self) -> bool {
        matches!(self.stack.last(), Some(Ctx::Para { .. }))
    }

    fn set_para(&mut self, level: u8, label: String) {
        if let Some(Ctx::Para { level: l, label: lb, .. }) = self.stack.last_mut() {
            *l = level;
            *lb = label;
        }
    }

    fn text(&mut self, s: &str) {
        if let Some(Ctx::Para { text, .. }) = self.stack.last_mut() {
            clean_push(text, s);
        }
    }

    fn para_text_mut(&mut self) -> Option<&mut String> {
        match self.stack.last_mut() {
            Some(Ctx::Para { text, .. }) => Some(text),
            _ => None,
        }
    }

    fn emit(&mut self, b: Block) {
        match self.stack.last_mut() {
            None => self.blocks.push(b),
            Some(Ctx::Para { after, .. }) => after.push(b),
            Some(Ctx::Cell(s)) | Some(Ctx::Note(_, s)) => {
                let t = block_text(&b);
                if !t.trim().is_empty() {
                    if !s.is_empty() {
                        s.push('\n');
                    }
                    s.push_str(&t);
                }
            }
            Some(Ctx::Table { rows }) => {
                // text between cells (malformed): keep it in the last cell
                let t = block_text(&b);
                if let Some(c) = rows.last_mut().and_then(|r| r.last_mut())
                    && !t.trim().is_empty()
                {
                    c.push('\n');
                    c.push_str(&t);
                }
            }
        }
    }

    fn end_para(&mut self) {
        if let Some(Ctx::Para { level, label, text, after }) = self.stack.pop() {
            self.emit(Block::Para { style_level: level, list_label: label, text });
            for b in after {
                self.emit(b);
            }
        }
    }

    fn table(&mut self) {
        self.stack.push(Ctx::Table { rows: Vec::new() });
    }

    fn row(&mut self) {
        if let Some(Ctx::Table { rows }) = self.stack.last_mut() {
            rows.push(Vec::new());
        }
    }

    fn cell(&mut self) {
        if matches!(self.stack.last(), Some(Ctx::Table { .. })) {
            self.stack.push(Ctx::Cell(String::new()));
        }
    }

    fn end_cell(&mut self) {
        if !matches!(self.stack.last(), Some(Ctx::Cell(_))) {
            return;
        }
        let Some(Ctx::Cell(s)) = self.stack.pop() else { return };
        if let Some(Ctx::Table { rows }) = self.stack.last_mut() {
            if rows.is_empty() {
                rows.push(Vec::new());
            }
            rows.last_mut().unwrap().push(s);
        }
    }

    fn end_table(&mut self) {
        while matches!(self.stack.last(), Some(Ctx::Cell(_)) | Some(Ctx::Para { .. })) {
            if self.in_para() {
                self.end_para();
            } else {
                self.end_cell();
            }
        }
        if let Some(Ctx::Table { mut rows }) = self.stack.pop() {
            rows.retain(|r| !r.is_empty());
            if !rows.is_empty() {
                self.emit(Block::Table { rows });
            }
        }
    }

    fn note(&mut self, kind: NoteKind) {
        self.stack.push(Ctx::Note(kind, String::new()));
    }

    fn end_note(&mut self) {
        while self.in_para() {
            self.end_para();
        }
        if let Some(Ctx::Note(kind, text)) = self.stack.pop() {
            if !text.trim().is_empty() {
                self.emit(Block::Note { kind, text });
            }
        }
    }

    fn finish(mut self) -> Vec<Block> {
        while let Some(top) = self.stack.last() {
            match top {
                Ctx::Para { .. } => self.end_para(),
                Ctx::Cell(_) => self.end_cell(),
                Ctx::Table { .. } => self.end_table(),
                Ctx::Note(..) => self.end_note(),
            }
        }
        self.blocks
    }
}

/// Skips the rest of the element just started (its end included).
fn skip(r: &mut Reader) {
    let mut depth = 1usize;
    while let Some(e) = r.next_event() {
        match e {
            Event::Start { .. } => depth += 1,
            Event::End { .. } => {
                depth -= 1;
                if depth == 0 {
                    return;
                }
            }
            Event::Text(_) => {}
        }
    }
}

// ---------------------------------------------------------------------------------------
// Numbers for list labels.

fn roman(mut n: usize, upper: bool) -> String {
    if n == 0 || n >= 4000 {
        return n.to_string();
    }
    let t = [
        (1000, "m"),
        (900, "cm"),
        (500, "d"),
        (400, "cd"),
        (100, "c"),
        (90, "xc"),
        (50, "l"),
        (40, "xl"),
        (10, "x"),
        (9, "ix"),
        (5, "v"),
        (4, "iv"),
        (1, "i"),
    ];
    let mut s = String::new();
    for (v, r) in t {
        while n >= v {
            s.push_str(r);
            n -= v;
        }
    }
    if upper { s.to_uppercase() } else { s }
}

fn letters(n: usize, upper: bool) -> String {
    if n == 0 {
        return String::from("0");
    }
    let c = (b'a' + ((n - 1) % 26) as u8) as char;
    let s: String = std::iter::repeat_n(c, (n - 1) / 26 + 1).collect();
    if upper { s.to_uppercase() } else { s }
}

const GANADA: [char; 14] = ['가', '나', '다', '라', '마', '바', '사', '아', '자', '차', '카', '타', '파', '하'];
const CHOSUNG: [char; 14] = ['ㄱ', 'ㄴ', 'ㄷ', 'ㄹ', 'ㅁ', 'ㅂ', 'ㅅ', 'ㅇ', 'ㅈ', 'ㅊ', 'ㅋ', 'ㅌ', 'ㅍ', 'ㅎ'];
const KOREAN_DIGITS: [char; 10] = ['영', '일', '이', '삼', '사', '오', '육', '칠', '팔', '구'];

fn korean_counting(n: usize) -> String {
    if n == 0 || n >= 10000 {
        return n.to_string();
    }
    let mut s = String::new();
    for (unit, name) in [(1000, "천"), (100, "백"), (10, "십")] {
        let d = (n / unit) % 10;
        if d > 0 {
            if d > 1 {
                s.push(KOREAN_DIGITS[d]);
            }
            s.push_str(name);
        }
    }
    if n % 10 > 0 {
        s.push(KOREAN_DIGITS[n % 10]);
    }
    s
}

/// Formats `n` in a Word/OWPML numbering format.
pub fn format_number(n: usize, fmt: &str) -> String {
    let cycle = |t: &[char]| if n == 0 { n.to_string() } else { t[(n - 1) % t.len()].to_string() };
    match fmt {
        "decimal" | "DIGIT" => n.to_string(),
        "decimalZero" => format!("{n:02}"),
        "upperRoman" | "ROMAN_CAPITAL" => roman(n, true),
        "lowerRoman" | "ROMAN_SMALL" => roman(n, false),
        "upperLetter" | "LATIN_CAPITAL" => letters(n, true),
        "lowerLetter" | "LATIN_SMALL" => letters(n, false),
        "ganada" | "HANGUL_SYLLABLE" => cycle(&GANADA),
        "chosung" | "HANGUL_JAMO" => cycle(&CHOSUNG),
        "decimalEnclosedCircle" | "decimalEnclosedCircleChinese" | "CIRCLED_DIGIT" if (1..=20).contains(&n) => {
            char::from_u32(0x2460 + n as u32 - 1).unwrap().to_string()
        }
        "decimalFullWidth" => n.to_string().chars().map(|c| char::from_u32(c as u32 - 0x30 + 0xFF10).unwrap()).collect(),
        "koreanCounting" | "koreanLegal" | "HANGUL_PHONETIC" => korean_counting(n),
        "koreanDigital" | "koreanDigital2" => n.to_string().chars().map(|c| KOREAN_DIGITS[c as usize - 0x30]).collect(),
        "none" => String::new(),
        _ => n.to_string(),
    }
}

#[derive(Clone, Default)]
struct Level {
    start: usize,
    fmt: String,
    text: String,
}

#[derive(Default)]
struct Numbering {
    abstract_levels: HashMap<String, Vec<Level>>,
    num_abstract: HashMap<String, (String, HashMap<usize, usize>)>,
    counters: HashMap<String, [usize; 9]>,
}

impl Numbering {
    fn parse(x: &str) -> Numbering {
        let mut n = Numbering::default();
        let mut r = Reader::new(x);
        let mut cur_abs: Option<String> = None;
        let mut cur_lvl: Option<usize> = None;
        let mut cur_num: Option<String> = None;
        let mut over_lvl: Option<usize> = None;
        while let Some(e) = r.next_event() {
            match e {
                Event::Start { name, attrs, .. } => match local(name) {
                    "abstractNum" => {
                        let id = attr(&attrs, "w:abstractNumId").unwrap_or("").to_string();
                        n.abstract_levels.insert(id.clone(), vec![Level { start: 1, ..Level::default() }; 9]);
                        cur_abs = Some(id);
                    }
                    "lvl" if cur_abs.is_some() => {
                        cur_lvl = attr(&attrs, "w:ilvl").and_then(|v| v.parse().ok()).filter(|&l: &usize| l < 9);
                    }
                    "start" | "numFmt" | "lvlText" => {
                        let v = attr(&attrs, "w:val").unwrap_or("").to_string();
                        if let (Some(a), Some(l)) = (&cur_abs, cur_lvl) {
                            let lv = &mut n.abstract_levels.get_mut(a).unwrap()[l];
                            match local(name) {
                                "start" => lv.start = v.parse().unwrap_or(1),
                                "numFmt" => lv.fmt = v,
                                _ => lv.text = v,
                            }
                        }
                    }
                    "num" => {
                        let id = attr(&attrs, "w:numId").unwrap_or("").to_string();
                        n.num_abstract.insert(id.clone(), (String::new(), HashMap::new()));
                        cur_num = Some(id);
                    }
                    "abstractNumId" if cur_num.is_some() => {
                        let v = attr(&attrs, "w:val").unwrap_or("").to_string();
                        n.num_abstract.get_mut(cur_num.as_ref().unwrap()).unwrap().0 = v;
                    }
                    "lvlOverride" => over_lvl = attr(&attrs, "w:ilvl").and_then(|v| v.parse().ok()),
                    "startOverride" => {
                        if let (Some(id), Some(l)) = (&cur_num, over_lvl) {
                            let v = attr(&attrs, "w:val").and_then(|v| v.parse().ok()).unwrap_or(1);
                            n.num_abstract.get_mut(id).unwrap().1.insert(l, v);
                        }
                    }
                    _ => {}
                },
                Event::End { name } => match local(name) {
                    "abstractNum" => cur_abs = None,
                    "lvl" => cur_lvl = None,
                    "num" => cur_num = None,
                    "lvlOverride" => over_lvl = None,
                    _ => {}
                },
                Event::Text(_) => {}
            }
        }
        n
    }

    /// The label of the next paragraph numbered `num_id` at level `ilvl`.
    fn next(&mut self, num_id: &str, ilvl: usize) -> String {
        if num_id == "0" || ilvl >= 9 {
            return String::new();
        }
        let Some((abs, overrides)) = self.num_abstract.get(num_id) else { return String::new() };
        let Some(levels) = self.abstract_levels.get(abs) else { return String::new() };
        let start = |l: usize| overrides.get(&l).copied().unwrap_or(levels[l].start);
        let c = self.counters.entry(num_id.to_string()).or_insert([0; 9]);
        c[ilvl] = if c[ilvl] == 0 { start(ilvl) } else { c[ilvl] + 1 };
        for d in ilvl + 1..9 {
            c[d] = 0;
        }
        let lv = &levels[ilvl];
        if lv.fmt == "bullet" {
            return String::from("•");
        }
        let mut out = String::new();
        let mut chars = lv.text.chars().peekable();
        while let Some(ch) = chars.next() {
            if ch == '%' {
                if let Some(d) = chars.peek().and_then(|d| d.to_digit(10)).filter(|&d| (1..=9).contains(&d)) {
                    chars.next();
                    let l = d as usize - 1;
                    let v = if c[l] == 0 { start(l) } else { c[l] };
                    out.push_str(&format_number(v, &levels[l].fmt));
                    continue;
                }
            }
            out.push(ch);
        }
        out
    }
}

/// Heading level of a style name: `heading 2`, `Heading2`, `제목 2`, `개요 2`, `Outline 2`.
fn heading_level(name: &str) -> u8 {
    let n = name.trim().to_lowercase();
    for p in ["heading", "제목", "개요", "outline"] {
        if let Some(rest) = n.strip_prefix(p)
            && let Ok(v) = rest.trim().parse::<u8>()
            && (1..=9).contains(&v)
        {
            return v;
        }
    }
    if n == "title" || n == "제목" { 1 } else { 0 }
}

// ---------------------------------------------------------------------------------------
// DOCX

#[derive(Clone, Default)]
struct DocxStyle {
    level: u8,
    num: Option<(String, usize)>,
}

fn docx_styles(x: &str) -> HashMap<String, DocxStyle> {
    let mut out = HashMap::new();
    let mut r = Reader::new(x);
    let mut cur: Option<(String, DocxStyle)> = None;
    let mut num_id: Option<String> = None;
    let mut ilvl = 0usize;
    while let Some(e) = r.next_event() {
        match e {
            Event::Start { name, attrs, .. } => match local(name) {
                "style" => cur = Some((attr(&attrs, "w:styleId").unwrap_or("").to_string(), DocxStyle::default())),
                "name" => {
                    if let Some((_, s)) = cur.as_mut() {
                        s.level = s.level.max(heading_level(attr(&attrs, "w:val").unwrap_or("")));
                    }
                }
                "outlineLvl" => {
                    if let Some((_, s)) = cur.as_mut() {
                        let v: u8 = attr(&attrs, "w:val").and_then(|v| v.parse().ok()).unwrap_or(9);
                        if v < 9 {
                            s.level = v + 1;
                        }
                    }
                }
                "numId" if cur.is_some() => num_id = attr(&attrs, "w:val").map(str::to_string),
                "ilvl" if cur.is_some() => ilvl = attr(&attrs, "w:val").and_then(|v| v.parse().ok()).unwrap_or(0),
                _ => {}
            },
            Event::End { name } if local(name) == "style" => {
                if let Some((id, mut s)) = cur.take() {
                    if let Some(n) = num_id.take() {
                        s.num = Some((n, ilvl));
                    }
                    ilvl = 0;
                    out.insert(id, s);
                }
            }
            _ => {}
        }
    }
    out
}

/// Footnotes or endnotes by id (separators skipped).
fn docx_notes(x: &str, opts: &Options) -> HashMap<String, String> {
    let mut out = HashMap::new();
    let mut r = Reader::new(x);
    while let Some(e) = r.next_event() {
        if let Event::Start { name, attrs, empty: false } = e
            && matches!(local(name), "footnote" | "endnote")
        {
            let id = attr(&attrs, "w:id").unwrap_or("").to_string();
            let sep = attr(&attrs, "w:type").is_some_and(|t| t != "normal");
            let mut b = Builder::default();
            let mut ctx = DocxCtx::new(opts);
            docx_walk(&mut r, &mut b, &mut ctx, Some(name));
            if !sep {
                let text: Vec<String> = b.finish().iter().map(block_text).filter(|t| !t.trim().is_empty()).collect();
                out.insert(id, text.join("\n"));
            }
        }
    }
    out
}

struct DocxCtx<'o> {
    opts: &'o Options,
    numbering: Numbering,
    styles: HashMap<String, DocxStyle>,
    footnotes: HashMap<String, String>,
    endnotes: HashMap<String, String>,
    tracked: usize,
    hidden: usize,
}

impl<'o> DocxCtx<'o> {
    fn new(opts: &'o Options) -> DocxCtx<'o> {
        DocxCtx {
            opts,
            numbering: Numbering::default(),
            styles: HashMap::new(),
            footnotes: HashMap::new(),
            endnotes: HashMap::new(),
            tracked: 0,
            hidden: 0,
        }
    }
}

/// Walks WordprocessingML until the end of `until` (or the end of input).
fn docx_walk(r: &mut Reader, b: &mut Builder, cx: &mut DocxCtx, until: Option<&str>) {
    let mut in_t = false;
    // paragraph properties being read
    let mut ppr: Option<(Option<String>, Option<String>, Option<usize>, Option<u8>)> = None;
    while let Some(e) = r.next_event() {
        match e {
            Event::Start { name, attrs, empty } => {
                let l = local(name);
                if ppr.is_some() {
                    let p = ppr.as_mut().unwrap();
                    match l {
                        "pStyle" => p.0 = attr(&attrs, "w:val").map(str::to_string),
                        "numId" => p.1 = attr(&attrs, "w:val").map(str::to_string),
                        "ilvl" => p.2 = attr(&attrs, "w:val").and_then(|v| v.parse().ok()),
                        "outlineLvl" => {
                            p.3 = attr(&attrs, "w:val").and_then(|v| v.parse::<u8>().ok()).filter(|&v| v < 9).map(|v| v + 1)
                        }
                        "rPr" | "pPrChange" | "sectPr" if !empty => skip(r),
                        _ => {}
                    }
                    continue;
                }
                if l == "Fallback" && !empty {
                    skip(r);
                    continue;
                }
                if !(name.starts_with("w:") || !name.contains(':')) {
                    continue;
                }
                match l {
                    "instrText" | "delInstrText" if !empty => skip(r),
                    "p" => b.para(),
                    "pPr" if !empty => ppr = Some((None, None, None, None)),
                    "t" => in_t = !empty,
                    "delText" => in_t = !empty && cx.opts.tracked == Tracked::Reject,
                    "tab" => b.text("\t"),
                    "br" => {
                        if !matches!(attr(&attrs, "w:type"), Some("page") | Some("column")) {
                            b.text("\n")
                        }
                    }
                    "cr" => b.text("\n"),
                    "noBreakHyphen" => b.text("-"),
                    "ins" | "moveTo" if !empty => {
                        cx.tracked += 1;
                        if cx.opts.tracked == Tracked::Reject {
                            skip(r);
                        }
                    }
                    "del" | "moveFrom" if !empty => {
                        cx.tracked += 1;
                        if cx.opts.tracked == Tracked::Accept {
                            skip(r);
                        }
                    }
                    "vanish" => {
                        if attr(&attrs, "w:val").is_none_or(|v| v != "0" && v != "false") {
                            cx.hidden += 1;
                        }
                    }
                    "rPrChange" | "tblPr" | "tblGrid" | "trPr" | "tcPr" | "sectPr"
                        if !empty =>
                    {
                        skip(r)
                    }
                    "tbl" => b.table(),
                    "tr" => b.row(),
                    "tc" => b.cell(),
                    "footnoteReference" | "endnoteReference" => {
                        let id = attr(&attrs, "w:id").unwrap_or("");
                        let (map, kind) = if l == "footnoteReference" {
                            (&cx.footnotes, NoteKind::Footnote)
                        } else {
                            (&cx.endnotes, NoteKind::Endnote)
                        };
                        if let Some(t) = map.get(id).filter(|t| !t.trim().is_empty()) {
                            let note = Block::Note { kind, text: t.clone() };
                            match b.stack.iter_mut().rev().find(|c| matches!(c, Ctx::Para { .. })) {
                                Some(Ctx::Para { after, .. }) => after.push(note),
                                _ => b.emit(note),
                            }
                        }
                    }
                    _ => {}
                }
            }
            Event::End { name } => {
                let l = local(name);
                if ppr.is_some() {
                    if l == "pPr" {
                        let (style, num, ilvl, outline) = ppr.take().unwrap();
                        let st = style.as_ref().and_then(|s| cx.styles.get(s)).cloned().unwrap_or_default();
                        let level = outline.unwrap_or(st.level);
                        let (num, ilvl) = match (num, st.num) {
                            (Some(n), _) => (Some(n), ilvl.unwrap_or(0)),
                            (None, Some((n, sl))) => (Some(n), ilvl.unwrap_or(sl)),
                            (None, None) => (None, 0),
                        };
                        let label = num.map(|n| cx.numbering.next(&n, ilvl)).unwrap_or_default();
                        b.set_para(level, label);
                    }
                    continue;
                }
                if Some(name) == until {
                    return;
                }
                if !(name.starts_with("w:") || !name.contains(':')) {
                    continue;
                }
                match l {
                    "p" => b.end_para(),
                    "t" | "delText" => in_t = false,
                    "tc" => b.end_cell(),
                    "tbl" => b.end_table(),
                    _ => {}
                }
            }
            Event::Text(t) => {
                if in_t {
                    b.text(&t);
                }
            }
        }
    }
}

fn docx(parts: &Parts, opts: &Options) -> Result<Doc, Error> {
    let body = part(parts, "word/document.xml").ok_or(Error::Missing("word/document.xml"))?;
    let mut cx = DocxCtx::new(opts);
    if let Some(n) = part(parts, "word/numbering.xml") {
        cx.numbering = Numbering::parse(&utf8(n));
    }
    if let Some(s) = part(parts, "word/styles.xml") {
        cx.styles = docx_styles(&utf8(s));
    }
    if let Some(f) = part(parts, "word/footnotes.xml") {
        cx.footnotes = docx_notes(&utf8(f), opts);
    }
    if let Some(f) = part(parts, "word/endnotes.xml") {
        cx.endnotes = docx_notes(&utf8(f), opts);
    }
    let text = utf8(body);
    let mut r = Reader::new(&text);
    let mut b = Builder::default();
    docx_walk(&mut r, &mut b, &mut cx, None);
    if let Some(e) = r.error {
        if b.blocks.is_empty() && b.stack.is_empty() {
            return Err(Error::Xml(e));
        }
    }
    let mut blocks = b.finish();
    // headers and footers, each distinct text once, at the end
    let mut hf: Vec<&(String, Vec<u8>)> = parts
        .iter()
        .filter(|(n, _)| {
            let n = n.to_ascii_lowercase();
            n.starts_with("word/") && !n[5..].contains('/') && (n[5..].starts_with("header") || n[5..].starts_with("footer"))
        })
        .collect();
    hf.sort_by(|a, b| a.0.cmp(&b.0));
    let mut seen: Vec<String> = Vec::new();
    for (n, d) in hf {
        let kind = if n.to_ascii_lowercase().contains("header") { NoteKind::Header } else { NoteKind::Footer };
        let x = utf8(d);
        let mut r = Reader::new(&x);
        let mut hb = Builder::default();
        let mut c2 = DocxCtx::new(opts);
        docx_walk(&mut r, &mut hb, &mut c2, None);
        let text: Vec<String> = hb.finish().iter().map(block_text).filter(|t| !t.trim().is_empty()).collect();
        let text = text.join("\n");
        if !text.trim().is_empty() && !seen.contains(&text) {
            seen.push(text.clone());
            blocks.push(Block::Note { kind, text });
        }
    }
    Ok(Doc { blocks, tracked_changes: cx.tracked, hidden_runs: cx.hidden })
}

// ---------------------------------------------------------------------------------------
// HWPX

fn hwpx_styles(x: &str) -> HashMap<String, u8> {
    let mut out = HashMap::new();
    let mut r = Reader::new(x);
    while let Some(e) = r.next_event() {
        if let Event::Start { name, attrs, .. } = e
            && local(name) == "style"
        {
            let id = attr(&attrs, "id").unwrap_or("").to_string();
            let lv = heading_level(attr(&attrs, "name").unwrap_or("")).max(heading_level(attr(&attrs, "engName").unwrap_or("")));
            out.insert(id, lv);
        }
    }
    out
}

fn section_number(name: &str) -> Option<u32> {
    let n = name.to_ascii_lowercase();
    let rest = n.strip_prefix("contents/section")?.strip_suffix(".xml")?;
    rest.parse().ok()
}

fn hwpx(parts: &Parts, opts: &Options) -> Result<Doc, Error> {
    let mut sections: Vec<(u32, &[u8])> =
        parts.iter().filter_map(|(n, d)| section_number(n).map(|k| (k, d.as_slice()))).collect();
    if sections.is_empty() {
        return Err(Error::Missing("Contents/section0.xml"));
    }
    sections.sort_by_key(|s| s.0);
    let styles = part(parts, "Contents/header.xml").map(|h| hwpx_styles(&utf8(h))).unwrap_or_default();
    let mut b = Builder::default();
    let mut tracked = 0usize;
    let mut first_err = None;
    for (_, data) in sections {
        let x = utf8(data);
        let mut r = Reader::new(&x);
        let mut in_t = 0usize;
        let mut suppress = false;
        while let Some(e) = r.next_event() {
            match e {
                Event::Start { name, attrs, empty } => match local(name) {
                    "p" => {
                        b.para();
                        let lv = attr(&attrs, "styleIDRef").and_then(|s| styles.get(s)).copied().unwrap_or(0);
                        b.set_para(lv, String::new());
                    }
                    "t" if !empty => in_t += 1,
                    "tab" if in_t > 0 && !suppress => b.text("\t"),
                    "lineBreak" if in_t > 0 && !suppress => b.text("\n"),
                    "hyphen" if in_t > 0 && !suppress => b.text("-"),
                    "nbSpace" | "fwSpace" if in_t > 0 && !suppress => b.text(" "),
                    "insertBegin" => {
                        tracked += 1;
                        suppress = opts.tracked == Tracked::Reject;
                    }
                    "deleteBegin" => {
                        tracked += 1;
                        suppress = opts.tracked == Tracked::Accept;
                    }
                    "insertEnd" | "deleteEnd" => suppress = false,
                    "tbl" => b.table(),
                    "tr" => b.row(),
                    "tc" => b.cell(),
                    "header" if !empty => b.note(NoteKind::Header),
                    "footer" if !empty => b.note(NoteKind::Footer),
                    "footNote" if !empty => b.note(NoteKind::Footnote),
                    "endNote" if !empty => b.note(NoteKind::Endnote),
                    "secPr" | "linesegarray" | "fieldBegin" if !empty => skip(&mut r),
                    _ => {}
                },
                Event::End { name } => match local(name) {
                    "p" => {
                        if b.in_para() {
                            b.end_para()
                        }
                    }
                    "t" => in_t = in_t.saturating_sub(1),
                    "tc" => b.end_cell(),
                    "tbl" => b.end_table(),
                    "header" | "footer" | "footNote" | "endNote" => {
                        if b.stack.iter().any(|c| matches!(c, Ctx::Note(..))) {
                            b.end_note()
                        }
                    }
                    _ => {}
                },
                Event::Text(t) => {
                    if in_t > 0 && !suppress {
                        b.text(&t);
                    }
                }
            }
        }
        if let Some(e) = r.error {
            first_err.get_or_insert(e);
        }
    }
    let blocks = b.finish();
    if blocks.is_empty()
        && let Some(e) = first_err
    {
        return Err(Error::Xml(e));
    }
    Ok(Doc { blocks, tracked_changes: tracked, hidden_runs: 0 })
}

// ---------------------------------------------------------------------------------------
// ODT

/// Tracked-change regions: id → (is insertion, deleted text).
fn odt_changes(x: &str) -> HashMap<String, (bool, String)> {
    let mut out = HashMap::new();
    let mut r = Reader::new(x);
    let mut id: Option<String> = None;
    let mut ins = false;
    let mut del: Option<String> = None;
    let mut in_info = 0usize;
    while let Some(e) = r.next_event() {
        match e {
            Event::Start { name, attrs, empty } => match name {
                "text:changed-region" => {
                    id = attr(&attrs, "text:id").or_else(|| attr(&attrs, "xml:id")).map(str::to_string);
                    ins = false;
                    del = None;
                }
                "text:insertion" => ins = true,
                "text:deletion" => del = Some(String::new()),
                "office:change-info" if !empty => in_info += 1,
                "text:p" | "text:h" => {
                    if let Some(d) = del.as_mut()
                        && !d.is_empty()
                    {
                        d.push('\n');
                    }
                }
                "text:s" => {
                    if let Some(d) = del.as_mut() {
                        let n = attr(&attrs, "text:c").and_then(|v| v.parse().ok()).unwrap_or(1usize).min(1000);
                        d.extend(std::iter::repeat_n(' ', n));
                    }
                }
                "text:tab" => {
                    if let Some(d) = del.as_mut() {
                        d.push('\t');
                    }
                }
                _ => {}
            },
            Event::End { name } => match name {
                "office:change-info" => in_info = in_info.saturating_sub(1),
                "text:changed-region" => {
                    if let Some(i) = id.take() {
                        out.insert(i, (ins, del.take().unwrap_or_default()));
                    }
                }
                _ => {}
            },
            Event::Text(t) => {
                if in_info == 0
                    && let Some(d) = del.as_mut()
                {
                    clean_push(d, &t);
                }
            }
        }
    }
    out
}

fn odt_text(b: &mut Builder, t: &str) {
    // ODF white space: runs of space, tab and line break are one space; leading space of
    // a paragraph is dropped.
    let Some(text) = b.para_text_mut() else { return };
    for c in t.chars() {
        let c = if matches!(c, '\n' | '\r' | '\t') { ' ' } else { c };
        if c == ' ' && (text.is_empty() || text.ends_with(' ')) {
            continue;
        }
        if c.is_control() {
            continue;
        }
        text.push(c);
    }
}

fn odt(parts: &Parts, opts: &Options) -> Result<Doc, Error> {
    let content = part(parts, "content.xml").ok_or(Error::Missing("content.xml"))?;
    let x = utf8(content);
    let changes = odt_changes(&x);
    let mut r = Reader::new(&x);
    let mut b = Builder::default();
    let mut in_body = false;
    let mut suppress: Option<String> = None;
    let mut label: Option<String> = None;
    while let Some(e) = r.next_event() {
        match e {
            Event::Start { name, attrs, empty } => {
                if name == "office:text" {
                    in_body = true;
                    continue;
                }
                if !in_body {
                    continue;
                }
                match name {
                    "text:tracked-changes" | "office:annotation" | "text:note-citation" | "svg:desc" | "svg:title"
                    | "text:sequence-decls" | "office:forms"
                        if !empty =>
                    {
                        skip(&mut r)
                    }
                    "text:p" | "text:h" => {
                        b.para();
                        let lv = if name == "text:h" {
                            attr(&attrs, "text:outline-level").and_then(|v| v.parse().ok()).unwrap_or(1u8).clamp(1, 9)
                        } else {
                            0
                        };
                        b.set_para(lv, label.take().unwrap_or_default());
                    }
                    "text:number" if !empty => label = Some(String::new()),
                    "text:s" if suppress.is_none() => {
                        let n = attr(&attrs, "text:c").and_then(|v| v.parse().ok()).unwrap_or(1usize).min(1000);
                        if let Some(t) = b.para_text_mut() {
                            t.extend(std::iter::repeat_n(' ', n));
                        }
                    }
                    "text:tab" if suppress.is_none() => b.text("\t"),
                    "text:line-break" if suppress.is_none() => b.text("\n"),
                    "text:change-start" => {
                        if let Some(id) = attr(&attrs, "text:change-id")
                            && let Some((ins, _)) = changes.get(id)
                            && *ins
                            && opts.tracked == Tracked::Reject
                        {
                            suppress = Some(id.to_string());
                        }
                    }
                    "text:change-end" => {
                        if suppress.as_deref() == attr(&attrs, "text:change-id") {
                            suppress = None;
                        }
                    }
                    "text:change" => {
                        if let Some(id) = attr(&attrs, "text:change-id")
                            && let Some((false, del)) = changes.get(id)
                            && opts.tracked == Tracked::Reject
                        {
                            b.text(del);
                        }
                    }
                    "table:table" => b.table(),
                    "table:table-row" => b.row(),
                    "table:table-cell" => b.cell(),
                    "table:covered-table-cell" if !empty => skip(&mut r),
                    "text:note" => {
                        let kind = if attr(&attrs, "text:note-class") == Some("endnote") {
                            NoteKind::Endnote
                        } else {
                            NoteKind::Footnote
                        };
                        if !empty {
                            b.note(kind);
                        }
                    }
                    _ => {}
                }
            }
            Event::End { name } => match name {
                "office:text" => in_body = false,
                "text:p" | "text:h" => {
                    if b.in_para() {
                        if let Some(t) = b.para_text_mut() {
                            let n = t.trim_end_matches(' ').len();
                            t.truncate(n);
                        }
                        b.end_para()
                    }
                }
                "table:table-cell" => b.end_cell(),
                "table:table" => b.end_table(),
                "text:note" => {
                    if b.stack.iter().any(|c| matches!(c, Ctx::Note(..))) {
                        b.end_note()
                    }
                }
                _ => {}
            },
            Event::Text(t) => {
                if let Some(l) = label.as_mut() {
                    if !b.in_para() {
                        l.push_str(t.trim());
                        continue;
                    }
                }
                if in_body && suppress.is_none() {
                    odt_text(&mut b, &t);
                }
            }
        }
    }
    let tracked = changes.len();
    let blocks = b.finish();
    if blocks.is_empty()
        && let Some(e) = r.error
    {
        return Err(Error::Xml(e));
    }
    Ok(Doc { blocks, tracked_changes: tracked, hidden_runs: 0 })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(name: &str, x: &str) -> (String, Vec<u8>) {
        (name.to_string(), x.as_bytes().to_vec())
    }

    fn paras(d: &Doc) -> Vec<String> {
        d.blocks.iter().map(block_text).collect()
    }

    #[test]
    fn docx_basics() {
        let doc = r#"<w:document xmlns:w="w" xmlns:mc="mc"><w:body>
<w:p><w:pPr><w:pStyle w:val="H1"/><w:tabs><w:tab w:val="left"/></w:tabs></w:pPr><w:r><w:t>목적</w:t></w:r></w:p>
<w:p><w:pPr><w:numPr><w:ilvl w:val="0"/><w:numId w:val="1"/></w:numPr></w:pPr><w:r><w:t xml:space="preserve">대금은 </w:t></w:r><w:del><w:r><w:delText>9,400,000</w:delText></w:r></w:del><w:ins><w:r><w:t>9,900,000</w:t></w:r></w:ins><w:r><w:t>원</w:t><w:tab/><w:t>끝</w:t></w:r><w:r><w:footnoteReference w:id="2"/></w:r></w:p>
<w:p><w:pPr><w:numPr><w:ilvl w:val="0"/><w:numId w:val="1"/></w:numPr></w:pPr><w:r><mc:AlternateContent><mc:Choice><w:txbxContent><w:p><w:r><w:t>글상자</w:t></w:r></w:p></w:txbxContent></mc:Choice><mc:Fallback><w:txbxContent><w:p><w:r><w:t>글상자</w:t></w:r></w:p></w:txbxContent></mc:Fallback></mc:AlternateContent><w:t>둘째</w:t></w:r></w:p>
<w:tbl><w:tblPr/><w:tr><w:tc><w:tcPr/><w:p><w:r><w:t>품목</w:t></w:r></w:p></w:tc><w:tc><w:p><w:r><w:t>금액</w:t></w:r></w:p><w:p><w:r><w:t>(원)</w:t></w:r></w:p></w:tc></w:tr></w:tbl>
<w:sectPr><w:headerReference/></w:sectPr></w:body></w:document>"#;
        let numbering = r#"<w:numbering xmlns:w="w"><w:abstractNum w:abstractNumId="7"><w:lvl w:ilvl="0"><w:start w:val="1"/><w:numFmt w:val="decimal"/><w:lvlText w:val="제%1조"/></w:lvl></w:abstractNum><w:num w:numId="1"><w:abstractNumId w:val="7"/></w:num></w:numbering>"#;
        let styles = r#"<w:styles xmlns:w="w"><w:style w:styleId="H1"><w:name w:val="heading 1"/></w:style></w:styles>"#;
        let notes = r#"<w:footnotes xmlns:w="w"><w:footnote w:type="separator" w:id="0"><w:p><w:r><w:t>---</w:t></w:r></w:p></w:footnote><w:footnote w:id="2"><w:p><w:r><w:t>부가세 별도</w:t></w:r></w:p></w:footnote></w:footnotes>"#;
        let header = r#"<w:hdr xmlns:w="w"><w:p><w:r><w:t>용역 계약서</w:t></w:r></w:p></w:hdr>"#;
        let parts = vec![
            p("word/document.xml", doc),
            p("word/numbering.xml", numbering),
            p("word/styles.xml", styles),
            p("word/footnotes.xml", notes),
            p("word/header1.xml", header),
        ];
        let d = extract(&parts, Kind::Docx).unwrap();
        assert_eq!(
            paras(&d),
            ["목적", "제1조 대금은 9,900,000원\t끝", "부가세 별도", "제2조 둘째", "글상자", "품목 금액\n(원)", "용역 계약서"]
        );
        assert!(matches!(d.blocks[0], Block::Para { style_level: 1, .. }));
        assert!(matches!(d.blocks[2], Block::Note { kind: NoteKind::Footnote, .. }));
        assert_eq!(d.tracked_changes, 2);
        let r = extract_with(&parts, Kind::Docx, &Options { tracked: Tracked::Reject }).unwrap();
        assert_eq!(paras(&r)[1], "제1조 대금은 9,400,000원\t끝");
    }

    #[test]
    fn hwpx_basics() {
        let sec = r#"<hs:sec xmlns:hs="s" xmlns:hp="p"><hp:p styleIDRef="2"><hp:run><hp:secPr><hp:t>x</hp:t></hp:secPr><hp:t>제1조(목적)</hp:t></hp:run></hp:p>
<hp:p><hp:run><hp:t>기간은 <hp:deleteBegin/>30<hp:deleteEnd/><hp:insertBegin/>60<hp:insertEnd/>일<hp:tab/>로 한다</hp:t></hp:run></hp:p>
<hp:p><hp:run><hp:tbl><hp:tr><hp:tc><hp:subList><hp:p><hp:run><hp:t>A</hp:t></hp:run></hp:p></hp:subList></hp:tc><hp:tc><hp:subList><hp:p><hp:run><hp:t>B</hp:t></hp:run></hp:p></hp:subList></hp:tc></hp:tr></hp:tbl></hp:run></hp:p>
<hp:p><hp:run><hp:ctrl><hp:header><hp:subList><hp:p><hp:run><hp:t>머리말</hp:t></hp:run></hp:p></hp:subList></hp:header></hp:ctrl></hp:run></hp:p></hs:sec>"#;
        let header = r#"<hh:head xmlns:hh="h"><hh:style id="2" name="개요 1" engName="Outline 1"/></hh:head>"#;
        let parts = vec![p("Contents/section0.xml", sec), p("Contents/header.xml", header)];
        let d = extract(&parts, Kind::Hwpx).unwrap();
        let t: Vec<String> = paras(&d).into_iter().filter(|s| !s.is_empty()).collect();
        assert_eq!(t, ["제1조(목적)", "기간은 60일\t로 한다", "A B", "머리말"]);
        assert!(matches!(d.blocks[0], Block::Para { style_level: 1, .. }));
        assert_eq!(d.tracked_changes, 2);
        let r = extract_with(&parts, Kind::Hwpx, &Options { tracked: Tracked::Reject }).unwrap();
        assert_eq!(paras(&r)[1], "기간은 30일\t로 한다");
    }

    #[test]
    fn odt_basics() {
        let c = r#"<office:document-content xmlns:office="o" xmlns:text="t" xmlns:table="tb"><office:body><office:text>
<text:tracked-changes><text:changed-region text:id="c1"><text:insertion><office:change-info><dc:creator>x</dc:creator></office:change-info></text:insertion></text:changed-region><text:changed-region text:id="c2"><text:deletion><office:change-info><dc:date>d</dc:date></office:change-info><text:p>삭제된 말</text:p></text:deletion></text:changed-region></text:tracked-changes>
<text:h text:outline-level="2">제목</text:h>
<text:p>가  나<text:s text:c="2"/>다<text:tab/>라<text:line-break/>마<text:change-start text:change-id="c1"/>추가<text:change-end text:change-id="c1"/><text:change text:change-id="c2"/></text:p>
<text:list><text:list-item><text:number>1.</text:number><text:p>항목<text:note text:note-class="footnote"><text:note-citation>1</text:note-citation><text:note-body><text:p>각주</text:p></text:note-body></text:note></text:p></text:list-item></text:list>
<table:table><table:table-row><table:table-cell><text:p>A</text:p></table:table-cell><table:covered-table-cell><text:p>X</text:p></table:covered-table-cell><table:table-cell><text:p>B</text:p></table:table-cell></table:table-row></table:table>
</office:text></office:body></office:document-content>"#;
        let parts = vec![p("content.xml", c)];
        let d = extract(&parts, Kind::Odt).unwrap();
        assert_eq!(paras(&d), ["제목", "가 나  다\t라\n마추가", "1. 항목", "각주", "A B"]);
        assert_eq!(d.tracked_changes, 2);
        let r = extract_with(&parts, Kind::Odt, &Options { tracked: Tracked::Reject }).unwrap();
        assert_eq!(paras(&r)[1], "가 나  다\t라\n마삭제된 말");
    }

    #[test]
    fn numbers() {
        assert_eq!(format_number(3, "ganada"), "다");
        assert_eq!(format_number(2, "decimalEnclosedCircle"), "②");
        assert_eq!(format_number(14, "upperRoman"), "XIV");
        assert_eq!(format_number(28, "lowerLetter"), "bb");
        assert_eq!(format_number(23, "koreanCounting"), "이십삼");
    }
}
