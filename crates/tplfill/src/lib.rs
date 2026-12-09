//! Fill Word (`.docx`) and Hangul (`.hwpx`) templates from a list of people,
//! one document per person and one combined document for printing, keeping
//! the template's formatting.
//!
//! Placeholders:
//!
//! - `{{key}}` and `{{key:spec}}` anywhere in body text, tables, text boxes,
//!   headers, footers and notes, even when Word or Hangul stored them cut
//!   across several runs (spell-check marks, bookmarks, formatting changes,
//!   tracked insertions). The value goes into the run where the placeholder
//!   starts, so it takes that run's look.
//! - Word mail-merge fields (`MERGEFIELD`, simple and complex), replaced by
//!   their value as plain text (the field code goes), with the `\b`, `\f`,
//!   `\*`, `\#` and `\@` switches.
//! - Word content controls by tag or title.
//! - Hangul click-here fields (누름틀) by field name (or guide text).
//! - Pictures by alternative text / description `{{key}}`: the frame stays,
//!   the picture is swapped and cropped to fill it.
//!
//! Input and output are package parts (`Vec<(name, bytes)>`) as a ZIP reader
//! gives them; packing is left to the caller (`zipkit` in the products).

#![no_std]
#![forbid(unsafe_code)]

extern crate alloc;
#[cfg(feature = "std")]
extern crate std;

mod combine;
mod docx;
mod fill;
pub mod format;
mod hwpx;
mod image;
mod opc;
mod plan;
mod scan;
pub mod xml;

use alloc::collections::BTreeMap;
use alloc::string::{String, ToString};
use alloc::vec;
use alloc::vec::Vec;

pub use format::default_format;

use plan::{Edit, Plan, Rep};
use scan::{Found, TSeg};

/// A person: column name → value (already text).
pub type Record = BTreeMap<String, String>;
/// A person's pictures: placeholder key → picture bytes (PNG, JPEG, GIF, BMP).
pub type Images = BTreeMap<String, Vec<u8>>;
/// Package parts: name → bytes.
pub type Parts = Vec<(String, Vec<u8>)>;

/// The template format.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// Word (Office Open XML).
    Docx,
    /// Hangul (OWPML).
    Hwpx,
}

impl Kind {
    /// Guesses the format from the part names.
    pub fn detect(parts: &[(String, Vec<u8>)]) -> Option<Kind> {
        let has = |n: &str| parts.iter().any(|(k, _)| norm_name(k).eq_ignore_ascii_case(n));
        if has("Contents/content.hpf")
            || parts.iter().any(|(k, v)| k == "mimetype" && v.starts_with(b"application/hwp"))
        {
            Some(Kind::Hwpx)
        } else if has("[Content_Types].xml") && parts.iter().any(|(k, _)| norm_name(k).starts_with("word/")) {
            Some(Kind::Docx)
        } else {
            None
        }
    }

    /// File extension.
    pub fn ext(self) -> &'static str {
        match self {
            Kind::Docx => "docx",
            Kind::Hwpx => "hwpx",
        }
    }
}

/// How a placeholder is written in the template.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum PlaceholderKind {
    /// `{{key}}` in the text.
    Braces,
    /// Word `MERGEFIELD key`.
    MergeField,
    /// Word content control with a tag or title.
    ContentControl,
    /// Hangul click-here (누름틀) or mail-merge field.
    ClickHere,
    /// A picture whose description is `{{key}}`.
    Picture,
}

impl PlaceholderKind {
    /// Short name (`braces`, `mergefield`, `control`, `clickhere`, `picture`).
    pub fn name(self) -> &'static str {
        match self {
            PlaceholderKind::Braces => "braces",
            PlaceholderKind::MergeField => "mergefield",
            PlaceholderKind::ContentControl => "control",
            PlaceholderKind::ClickHere => "clickhere",
            PlaceholderKind::Picture => "picture",
        }
    }
}

/// A MERGEFIELD `\*` case switch.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Case {
    #[default]
    None,
    Upper,
    Lower,
    FirstCap,
    Caps,
}

/// Where a placeholder sits.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Location {
    /// The part (`word/document.xml`, `word/header1.xml`, `Contents/section0.xml`).
    pub part: String,
    /// The paragraph's text with placeholders shown as `{{key}}` (at most 80 characters).
    pub context: String,
}

/// A placeholder of the template.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Placeholder {
    /// The record key it takes (for a content control with both, the tag).
    pub key: String,
    /// Format spec (`쉼표`, `날짜`, a field's picture switch), or empty.
    pub spec: String,
    pub kind: PlaceholderKind,
    pub locations: Vec<Location>,
}

/// Something in the template that is left as it is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Warning {
    pub part: String,
    pub msg: &'static str,
}

impl Warning {
    pub(crate) fn new(part: &str, msg: &'static str) -> Warning {
        Warning { part: part.to_string(), msg }
    }
}

/// Why a template cannot be used.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Error {
    /// A part the format needs is missing.
    MissingPart(&'static str),
    /// A part is not well-formed XML.
    Xml { part: String, offset: u32, msg: &'static str },
}

impl core::fmt::Display for Error {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Error::MissingPart(p) => write!(f, "missing part {p}"),
            Error::Xml { part, offset, msg } => write!(f, "{part}: byte {offset}: {msg}"),
        }
    }
}

/// One person's document.
#[derive(Clone, Debug, Default)]
pub struct Filled {
    pub parts: Parts,
    /// Template keys the record does not have (left as they are).
    pub missing: Vec<String>,
    /// Template keys the record has with an empty value (filled with nothing).
    pub blank: Vec<String>,
    /// Picture keys given bytes that are not PNG, JPEG, GIF or BMP (template picture kept).
    pub bad_images: Vec<String>,
}

/// What a list of people does with the template.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Report {
    /// Template keys no record has.
    pub missing: Vec<String>,
    /// Record keys the template does not use.
    pub unused: Vec<String>,
    /// For each record (by index) with any, the template keys it has empty.
    pub blank: Vec<(usize, Vec<String>)>,
}

#[derive(Clone, Debug)]
pub(crate) enum Pic {
    Docx(docx::DocxPic),
    Hwpx(hwpx::HwpxPic),
}

impl Pic {
    pub(crate) fn key(&self) -> &str {
        match self {
            Pic::Docx(p) => &p.key,
            Pic::Hwpx(p) => &p.key,
        }
    }
    pub(crate) fn part(&self) -> u32 {
        match self {
            Pic::Docx(p) => p.part,
            Pic::Hwpx(p) => p.part,
        }
    }
}

/// What happens to a part that is never filled.
#[derive(Clone, Debug)]
pub(crate) enum Fixed {
    Keep,
    Drop,
    Bytes(Vec<u8>),
}

/// A template read and compiled once, filled many times.
#[derive(Clone, Debug)]
pub struct Template {
    pub(crate) kind: Kind,
    pub(crate) parts: Parts,
    /// For each part: its plan when it holds placeholders.
    pub(crate) plans: Vec<Option<Plan>>,
    /// For each part: the fixed clean-up (thumbnail, mail-merge data source, preview picture).
    pub(crate) fixed: Vec<Fixed>,
    pub(crate) found: Found,
    pub(crate) pics: Vec<Pic>,
    pub(crate) used: Vec<bool>,
    pub(crate) pic_used: Vec<bool>,
    pub(crate) warnings: Vec<Warning>,
    /// Main body part (`word/document.xml`) or the first section.
    pub(crate) main: usize,
    /// Body parts in order (Word: just the main part; Hangul: every section).
    pub(crate) bodies: Vec<usize>,
    /// WordprocessingML prefix of the main part (for line breaks in values).
    pub(crate) wpfx: Vec<u8>,
}

pub(crate) fn norm_name(n: &str) -> String {
    n.trim_start_matches('/').replace('\\', "/")
}

pub(crate) fn section_number(name: &str) -> Option<u32> {
    let rest = name.strip_prefix("Contents/section")?;
    let num = rest.strip_suffix(".xml")?;
    if num.is_empty() || !num.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    num.parse().ok()
}

fn find_part(parts: &Parts, name: &str) -> Option<usize> {
    parts.iter().position(|(k, _)| k == name).or_else(|| parts.iter().position(|(k, _)| k.eq_ignore_ascii_case(name)))
}

/// The style id of Word's "Placeholder Text" character style.
fn placeholder_style(parts: &Parts) -> String {
    let Some(i) = find_part(parts, "word/styles.xml") else { return "PlaceholderText".to_string() };
    let src = &parts[i].1;
    let Ok(toks) = xml::tokenize(src) else { return "PlaceholderText".to_string() };
    let mut cur: Option<String> = None;
    for t in &toks {
        if !t.is_open() {
            continue;
        }
        match xml::local_name(t.name(src)) {
            b"style" => cur = xml::attr_local_str(src, t, b"styleId"),
            b"name" => {
                if let (Some(id), Some(v)) = (&cur, xml::attr_local_str(src, t, b"val")) {
                    if v.eq_ignore_ascii_case("Placeholder Text") {
                        return id.clone();
                    }
                }
            }
            _ => {}
        }
    }
    "PlaceholderText".to_string()
}

fn main_docx_name(parts: &Parts) -> String {
    find_part(parts, "_rels/.rels")
        .and_then(|i| {
            opc::read_rels(&parts[i].1)
                .into_iter()
                .find(|r| r.typ.ends_with("/officeDocument") && !r.external)
                .map(|r| opc::resolve("", &r.target))
        })
        .unwrap_or_else(|| "word/document.xml".to_string())
}

impl Template {
    /// Reads a template from its package parts.
    pub fn open(parts: Parts, kind: Kind) -> Result<Template, Error> {
        let parts: Parts = parts.into_iter().map(|(n, b)| (norm_name(&n), b)).collect();
        let mut warnings = Vec::new();
        let mut found = Found::default();
        let mut pics: Vec<Pic> = Vec::new();
        let n = parts.len();
        let mut plans: Vec<Option<Plan>> = vec![None; n];
        let mut targets: Vec<usize> = Vec::new();
        let main;
        let mut bodies = Vec::new();
        match kind {
            Kind::Docx => {
                let main_name = main_docx_name(&parts);
                main = find_part(&parts, &main_name).ok_or(Error::MissingPart("word/document.xml"))?;
                targets.push(main);
                bodies.push(main);
                let main_name = parts[main].0.clone();
                if let Some(ri) = find_part(&parts, &opc::rels_name(&main_name)) {
                    for r in opc::read_rels(&parts[ri].1) {
                        if r.external {
                            continue;
                        }
                        let t = r.typ.rsplit('/').next().unwrap_or("");
                        if matches!(t, "header" | "footer" | "footnotes" | "endnotes") {
                            if let Some(i) = find_part(&parts, &opc::resolve(&main_name, &r.target)) {
                                if !targets.contains(&i) {
                                    targets.push(i);
                                }
                            }
                        }
                    }
                }
            }
            Kind::Hwpx => {
                let mut secs: Vec<(u32, usize)> =
                    parts.iter().enumerate().filter_map(|(i, (k, _))| section_number(k).map(|s| (s, i))).collect();
                secs.sort_unstable();
                if secs.is_empty() {
                    return Err(Error::MissingPart("Contents/section0.xml"));
                }
                main = secs[0].1;
                targets.extend(secs.iter().map(|s| s.1));
                bodies.extend(secs.iter().map(|s| s.1));
            }
        }
        let ph_style = if kind == Kind::Docx { placeholder_style(&parts) } else { String::new() };
        let mut wpfx = b"w".to_vec();
        for &ti in &targets {
            let (name, src) = (&parts[ti].0, &parts[ti].1);
            let toks =
                xml::tokenize(src).map_err(|e| Error::Xml { part: name.clone(), offset: e.offset, msg: e.msg })?;
            let base = pics.len() as u32;
            let mut edits: Vec<Edit> = match kind {
                Kind::Docx => {
                    let r = docx::scan(src, &toks, ti as u32, name, &ph_style, &mut found, &mut warnings);
                    if ti == main {
                        wpfx = docx::Names::of(src, &toks).w;
                    }
                    pics.extend(r.pics.into_iter().map(Pic::Docx));
                    r.edits
                }
                Kind::Hwpx => {
                    let r = hwpx::scan(src, &toks, ti as u32, name, &mut found, &mut warnings);
                    pics.extend(r.pics.into_iter().map(Pic::Hwpx));
                    r.edits
                }
            };
            for e in edits.iter_mut() {
                if let Rep::Pic(id, _) = &mut e.rep {
                    *id += base;
                }
            }
            let edits = plan::settle(edits);
            if !edits.is_empty() {
                plans[ti] = Some(Plan::compile(src.len() as u32, &edits));
            }
        }
        let mut used = vec![false; found.holes.len()];
        let mut pic_used = vec![false; pics.len()];
        for p in plans.iter().flatten() {
            for h in p.holes() {
                used[h as usize] = true;
            }
            for q in p.pics() {
                pic_used[q as usize] = true;
            }
        }
        let fixed = match kind {
            Kind::Docx => fill::docx_fixed(&parts, main),
            Kind::Hwpx => fill::hwpx_fixed(&parts),
        };
        Ok(Template { kind, parts, plans, fixed, found, pics, used, pic_used, warnings, main, bodies, wpfx })
    }

    /// Reads a template, guessing the format from the part names.
    pub fn open_any(parts: Parts) -> Result<Template, Error> {
        let kind = Kind::detect(&parts).ok_or(Error::MissingPart("word/document.xml or Contents/section0.xml"))?;
        Template::open(parts, kind)
    }

    /// The template format.
    pub fn kind(&self) -> Kind {
        self.kind
    }

    /// Things in the template left as they are (fields inside other fields,
    /// content controls around table rows, ...).
    pub fn warnings(&self) -> &[Warning] {
        &self.warnings
    }

    /// The template's placeholders, in document order, one entry per key and kind.
    pub fn placeholders(&self) -> Vec<Placeholder> {
        let mut out: Vec<Placeholder> = Vec::new();
        for (i, h) in self.found.holes.iter().enumerate() {
            if !self.used[i] {
                continue;
            }
            let key = h.keys[0].clone();
            let loc = Location { part: self.parts[h.part as usize].0.clone(), context: self.context(h.para) };
            match out.iter_mut().find(|p| p.key == key && p.kind == h.kind) {
                Some(p) => {
                    if p.spec.is_empty() {
                        p.spec = h.spec.clone();
                    }
                    if !p.locations.contains(&loc) {
                        p.locations.push(loc);
                    }
                }
                None => out.push(Placeholder { key, spec: h.spec.clone(), kind: h.kind, locations: vec![loc] }),
            }
        }
        for (i, p) in self.pics.iter().enumerate() {
            if !self.pic_used[i] {
                continue;
            }
            let loc = Location { part: self.parts[p.part() as usize].0.clone(), context: String::new() };
            match out.iter_mut().find(|q| q.key == p.key() && q.kind == PlaceholderKind::Picture) {
                Some(q) => {
                    if !q.locations.contains(&loc) {
                        q.locations.push(loc)
                    }
                }
                None => out.push(Placeholder {
                    key: p.key().to_string(),
                    spec: String::new(),
                    kind: PlaceholderKind::Picture,
                    locations: vec![loc],
                }),
            }
        }
        out
    }

    /// Every record key the template can take (text and pictures), each once.
    pub fn keys(&self) -> Vec<String> {
        let mut out: Vec<String> = Vec::new();
        for (i, h) in self.found.holes.iter().enumerate() {
            if self.used[i] && !out.contains(&h.keys[0]) {
                out.push(h.keys[0].clone());
            }
        }
        for (i, p) in self.pics.iter().enumerate() {
            if self.pic_used[i] && !out.iter().any(|k| k == p.key()) {
                out.push(p.key().to_string());
            }
        }
        out
    }

    fn context(&self, para: u32) -> String {
        let Some(t) = self.found.texts.get(para as usize) else { return String::new() };
        let mut s = String::new();
        for seg in &t.segs {
            match seg {
                TSeg::Text(x) => s.push_str(x),
                TSeg::Hole(id) => {
                    let h = &self.found.holes[*id as usize];
                    s.push_str("{{");
                    s.push_str(&h.keys[0]);
                    s.push_str("}}");
                }
            }
        }
        let s: String = s.chars().map(|c| if c == '\n' || c == '\t' { ' ' } else { c }).collect();
        let s = s.trim();
        let mut out: String = s.chars().take(80).collect();
        if s.chars().count() > 80 {
            out.push('…');
        }
        out
    }

    /// What a list of people does with the template: keys no one has,
    /// columns the template does not use, and who has empty values.
    pub fn report(&self, records: &[Record]) -> Report {
        let keys = self.keys();
        let mut cols: Vec<&String> = Vec::new();
        for r in records {
            for k in r.keys() {
                if !cols.contains(&k) {
                    cols.push(k);
                }
            }
        }
        let has = |k: &str| cols.iter().any(|c| c.as_str() == k);
        let mut missing = Vec::new();
        for (i, h) in self.found.holes.iter().enumerate() {
            if self.used[i] && !h.keys.iter().any(|k| has(k)) && !missing.contains(&h.keys[0]) {
                missing.push(h.keys[0].clone());
            }
        }
        for (i, p) in self.pics.iter().enumerate() {
            if self.pic_used[i] && !has(p.key()) && !missing.iter().any(|m| m == p.key()) {
                missing.push(p.key().to_string());
            }
        }
        let mut all_keys: Vec<&str> = keys.iter().map(String::as_str).collect();
        for (i, h) in self.found.holes.iter().enumerate() {
            if self.used[i] {
                all_keys.extend(h.keys.iter().map(String::as_str));
            }
        }
        let unused = cols.iter().filter(|c| !all_keys.contains(&c.as_str())).map(|c| (*c).clone()).collect();
        let mut blank = Vec::new();
        for (ri, r) in records.iter().enumerate() {
            let mut b: Vec<String> = Vec::new();
            for (i, h) in self.found.holes.iter().enumerate() {
                if !self.used[i] {
                    continue;
                }
                if let Some(v) = h.keys.iter().find_map(|k| r.get(k)) {
                    if v.trim().is_empty() && !b.contains(&h.keys[0]) {
                        b.push(h.keys[0].clone());
                    }
                }
            }
            if !b.is_empty() {
                blank.push((ri, b));
            }
        }
        Report { missing, unused, blank }
    }

    /// The text of every paragraph that holds a placeholder, filled for one
    /// person (keys the record lacks stay `{{key}}`).
    pub fn preview(&self, record: &Record) -> Vec<String> {
        self.preview_with(record, &default_format)
    }

    /// [`Template::preview`] with a format hook.
    pub fn preview_with(&self, record: &Record, fmt: &dyn Fn(&str, &str, &str) -> String) -> Vec<String> {
        let mut out = Vec::new();
        for t in &self.found.texts {
            if !t.segs.iter().any(|s| matches!(s, TSeg::Hole(id) if self.used[*id as usize])) {
                continue;
            }
            let mut s = String::new();
            for seg in &t.segs {
                match seg {
                    TSeg::Text(x) => s.push_str(x),
                    TSeg::Hole(id) => {
                        let h = &self.found.holes[*id as usize];
                        match fill::value_text(h, record, fmt) {
                            Some(v) => s.push_str(&v),
                            None => {
                                s.push_str("{{");
                                s.push_str(&h.keys[0]);
                                s.push_str("}}");
                            }
                        }
                    }
                }
            }
            out.push(s);
        }
        out
    }

    /// One person's document, values formatted the default way.
    pub fn fill(&self, record: &Record, images: &Images) -> Filled {
        self.fill_with(record, images, &default_format)
    }

    /// One person's document; `fmt(key, spec, value)` formats each value
    /// (call [`default_format`] for specs it does not handle).
    pub fn fill_with(&self, record: &Record, images: &Images, fmt: &dyn Fn(&str, &str, &str) -> String) -> Filled {
        fill::fill(self, record, images, fmt)
    }

    /// One document with everyone, each person starting on a new page, for printing.
    pub fn combine(&self, records: &[Record], images: &[Images]) -> Parts {
        self.combine_with(records, images, &default_format)
    }

    /// [`Template::combine`] with a format hook.
    pub fn combine_with(
        &self,
        records: &[Record],
        images: &[Images],
        fmt: &dyn Fn(&str, &str, &str) -> String,
    ) -> Parts {
        combine::combine(self, records, images, fmt)
    }
}

/// Re-exported for tests and tools: package helpers.
pub mod package {
    pub use crate::opc::{Rel, read_rels, rels_name, resolve};
    /// The preview text Hangul shows for a section, at most `limit` characters.
    pub fn hwpx_preview_text(section: &[u8], limit: usize) -> alloc::string::String {
        crate::hwpx::preview_text(section, limit)
    }
}
