//! Collects findings and text items while the checkers run.

use crate::package::Package;
use crate::report::{Action, DocKind, Finding, Handle, Place, Report, TextItem, Where};
use crate::xml::{self, Element};
use alloc::collections::BTreeMap;
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

/// Bounds on what one scan keeps.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ScanLimits {
    /// Text items kept; past this only counts grow.
    pub max_texts: usize,
    /// Largest XML part read (bytes); larger ones are reported, not read.
    pub max_part: usize,
    pub xml: xml::Limits,
}

impl Default for ScanLimits {
    fn default() -> Self {
        ScanLimits { max_texts: 4_000_000, max_part: 256 << 20, xml: xml::Limits::default() }
    }
}

pub(crate) struct Sink {
    pub r: Report,
    part_ix: BTreeMap<String, u32>,
    pub limits: ScanLimits,
    dropped: usize,
}

impl Sink {
    pub fn new(kind: DocKind, limits: ScanLimits) -> Self {
        Sink { r: Report::new(kind), part_ix: BTreeMap::new(), limits, dropped: 0 }
    }

    pub fn part(&mut self, name: &str) -> u32 {
        if let Some(&i) = self.part_ix.get(name) {
            return i;
        }
        let i = self.r.parts.len() as u32;
        self.r.parts.push(name.into());
        self.part_ix.insert(name.into(), i);
        i
    }

    #[allow(clippy::too_many_arguments)]
    pub fn finding(
        &mut self,
        place: Place,
        part: &str,
        sheet: Option<&str>,
        count: u64,
        summary: String,
        examples: Vec<String>,
        action: Action,
    ) -> u32 {
        self.r.findings.push(Finding {
            place,
            part: part.into(),
            sheet: sheet.map(Into::into),
            count,
            summary,
            examples,
            action,
        });
        (self.r.findings.len() - 1) as u32
    }

    #[allow(clippy::too_many_arguments)]
    pub fn text(
        &mut self,
        place: Place,
        finding: Option<u32>,
        part: u32,
        at: Where,
        context: &str,
        text: &str,
        handle: Handle,
    ) {
        if text.trim().is_empty() {
            return;
        }
        if self.r.texts.len() >= self.limits.max_texts {
            self.dropped += 1;
            return;
        }
        self.r.texts.push(TextItem { place, finding, part, at, context: context.into(), text: text.into(), handle });
    }

    pub fn note(&mut self, s: String) {
        if !self.r.notes.contains(&s) {
            self.r.notes.push(s);
        }
    }

    /// Read an XML part as text; reports it as unreadable when it cannot be decoded.
    pub fn load(&mut self, pkg: &Package, part: &str) -> Option<String> {
        let bytes = pkg.get(part)?;
        if bytes.len() > self.limits.max_part {
            self.finding(
                Place::Unreadable,
                part,
                None,
                1,
                format!("'{part}' 부분이 너무 커서({} 바이트) 읽지 않았습니다.", fmt_n(bytes.len() as u64)),
                Vec::new(),
                Action::ReportOnly,
            );
            return None;
        }
        match xml::decode_part(bytes) {
            Ok((t, _)) => Some(t.into_owned()),
            Err(e) => {
                self.unreadable(part, e);
                None
            }
        }
    }

    /// Read and parse an XML part into a tree.
    pub fn dom(&mut self, pkg: &Package, part: &str) -> Option<(String, Element)> {
        let text = self.load(pkg, part)?;
        match xml::parse_with(&text, self.limits.xml) {
            Ok(e) => Some((text, e)),
            Err(e) => {
                self.unreadable(part, e);
                None
            }
        }
    }

    pub fn unreadable(&mut self, part: &str, e: xml::Error) {
        if self.r.findings.iter().any(|f| f.place == Place::Unreadable && f.part == part) {
            return;
        }
        self.finding(
            Place::Unreadable,
            part,
            None,
            1,
            format!("'{part}' 부분의 형식이 깨져 읽지 못했습니다 ({e})."),
            Vec::new(),
            Action::ReportOnly,
        );
    }

    pub fn finish(mut self) -> Report {
        if self.dropped > 0 {
            let n = self.dropped;
            self.note(format!("글 조각이 너무 많아 {}개는 개인정보 검사 목록에서 뺐습니다.", fmt_n(n as u64)));
        }
        self.r
    }
}

/// `1,234,567`
pub fn fmt_n(n: u64) -> String {
    let s = format!("{n}");
    let mut out = String::with_capacity(s.len() + s.len() / 3);
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(c);
    }
    out
}

/// Up to `n` examples, then "외 k".
pub fn examples(list: &[String], n: usize) -> Vec<String> {
    let mut v: Vec<String> = list.iter().take(n).cloned().collect();
    if list.len() > n {
        v.push(format!("외 {}", fmt_n((list.len() - n) as u64)));
    }
    v
}

/// Shorten text for a summary line.
pub fn clip(s: &str, max_chars: usize) -> String {
    let s = s.trim();
    if s.chars().count() <= max_chars {
        return s.into();
    }
    let mut out: String = s.chars().take(max_chars).collect();
    out.push('…');
    out
}

/// Handle for a text node child of `e` (its only child), or the whole content.
pub fn text_handle(part: u32, e: &Element) -> crate::report::Handle {
    match e.text_span() {
        Some((s, t)) => Handle::Span { part, start: s as u32, end: t as u32, attr: false },
        None => Handle::Inner { part, start: e.tag_end as u32, end: e.close_start as u32, tag: String::new() },
    }
}

/// Handle for the attribute `local` of `e`.
pub fn attr_handle(part: u32, e: &Element, local: &str) -> crate::report::Handle {
    match e.find_attr(local) {
        Some(a) => Handle::Span { part, start: a.value_start as u32, end: a.value_end as u32, attr: true },
        None => Handle::None,
    }
}
