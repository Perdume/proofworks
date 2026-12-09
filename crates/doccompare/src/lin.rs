//! A document as one text for the comparison engine, with a map back to where each piece
//! came from: a paragraph, a heading, a table cell, a note. Every non-empty paragraph, cell
//! and note is one unit; units are separated by `\n` (or by a blank line when line breaks
//! inside paragraphs are ignored, so the engine still sees the paragraphs).

use doctext::{Block, Doc, NoteKind};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Loc {
    Para,
    Heading(u8),
    /// Table, row and column, from 0.
    Cell {
        table: usize,
        row: usize,
        col: usize,
    },
    Note(NoteKind),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Unit {
    /// Byte range of the unit's text in [`Linear::text`] (the separator after it excluded).
    pub start: usize,
    pub end: usize,
    pub loc: Loc,
    /// Body paragraph number, from 1 (cells and notes carry the number of the paragraph
    /// before them).
    pub para_no: usize,
    /// Index in [`Linear::sections`] of the article or heading this unit falls under.
    pub section: Option<usize>,
}

#[derive(Clone, Debug, Default)]
pub struct Linear {
    pub text: String,
    pub units: Vec<Unit>,
    /// Labels of articles and headings: `제5조(대금 지급)`.
    pub sections: Vec<String>,
    pub tables: usize,
    pub paragraphs: usize,
}

/// `제5조`, `제 5 조`, `제12조의2` at the start of a paragraph, with what follows up to the
/// closing bracket of its title: the label a contract reader uses.
pub fn article_label(text: &str) -> Option<String> {
    let t = text.trim_start();
    let rest = t.strip_prefix('제')?;
    let rest = rest.trim_start();
    let digits = rest.chars().take_while(|c| c.is_ascii_digit()).count();
    if digits == 0 {
        return None;
    }
    let rest = rest[digits..].trim_start();
    let after = rest.strip_prefix('조')?;
    if after.starts_with(|c: char| c.is_alphabetic() && c != '의') {
        // 제5조항? 제3조문? — not an article heading
        return None;
    }
    Some(label_cut(t))
}

/// A short label from a heading or article paragraph: up to the first closing bracket, or
/// 28 characters.
fn label_cut(t: &str) -> String {
    let t = t.trim();
    if let Some(open) = t.find(['(', '（'])
        && let Some(close) = t[open..].find([')', '）'])
    {
        let end = open + close + t[open + close..].chars().next().unwrap().len_utf8();
        if t[..end].chars().count() <= 40 {
            return t[..end].to_string();
        }
    }
    let first_line = t.split('\n').next().unwrap_or("");
    let mut s: String = first_line.chars().take(28).collect();
    if first_line.chars().count() > 28 {
        s.push('…');
    }
    s
}

pub fn linearize(doc: &Doc, blank_line_between: bool) -> Linear {
    let sep = if blank_line_between { "\n\n" } else { "\n" };
    let mut l = Linear::default();
    let mut section: Option<usize> = None;
    let mut para_no = 0usize;
    let push = |l: &mut Linear, text: &str, loc: Loc, para_no: usize, section: Option<usize>| {
        let text = text.trim_end_matches(['\n', ' ', '\t']).trim_start_matches('\n');
        if text.trim().is_empty() {
            return;
        }
        if !l.units.is_empty() {
            l.text.push_str(sep);
        }
        let start = l.text.len();
        if blank_line_between {
            // a blank line inside a unit would split it
            let mut prev_nl = false;
            for c in text.chars() {
                if c == '\n' && prev_nl {
                    continue;
                }
                prev_nl = c == '\n';
                l.text.push(c);
            }
        } else {
            l.text.push_str(text);
        }
        l.units.push(Unit { start, end: l.text.len(), loc, para_no, section });
    };
    for b in &doc.blocks {
        match b {
            Block::Para(p) => {
                let (style_level, text) = (&p.style_level, &p.text);
                let full = if p.list_label.is_empty() {
                    text.clone()
                } else {
                    format!("{} {}", p.list_label, text.trim_start())
                };
                if full.trim().is_empty() {
                    continue;
                }
                para_no += 1;
                l.paragraphs += 1;
                if *style_level > 0 {
                    l.sections.push(label_cut(&full));
                    section = Some(l.sections.len() - 1);
                } else if let Some(lab) = article_label(&full) {
                    l.sections.push(lab);
                    section = Some(l.sections.len() - 1);
                }
                let loc = if *style_level > 0 { Loc::Heading(*style_level) } else { Loc::Para };
                push(&mut l, &full, loc, para_no, section);
            }
            Block::Table(doctext::Table { rows }) => {
                let table = l.tables;
                l.tables += 1;
                for (r, row) in rows.iter().enumerate() {
                    for (c, cell) in row.iter().enumerate() {
                        push(&mut l, cell, Loc::Cell { table, row: r, col: c }, para_no, section);
                    }
                }
            }
            Block::Note(n) => push(&mut l, &crate::input::note_text(&n.blocks), Loc::Note(n.kind), para_no, section),
        }
    }
    l
}

impl Linear {
    /// The unit containing byte `pos`, or the next one when `pos` is between units (the
    /// last one past the end); `None` when there are no units.
    pub fn unit_at(&self, pos: usize) -> Option<usize> {
        if self.units.is_empty() {
            return None;
        }
        let i = self.units.partition_point(|u| u.end < pos);
        if i < self.units.len() && pos < self.units[i].start && i > 0 && self.units[i - 1].end == pos {
            return Some(i - 1);
        }
        Some(i.min(self.units.len() - 1))
    }

    /// Unit index `i` such that `pos` lies between unit `i-1` and unit `i` (in the separator,
    /// or at either edge of it); `None` when `pos` is inside a unit's text.
    pub fn cut_at(&self, pos: usize) -> Option<usize> {
        let n = self.units.len();
        if n == 0 || pos <= self.units[0].start {
            return Some(0);
        }
        if pos >= self.units[n - 1].end {
            return Some(n);
        }
        let i = self.units.partition_point(|u| u.start < pos);
        // units[i-1].start < pos <= units[i].start (if i < n)
        if self.units[i - 1].end <= pos { Some(i) } else { None }
    }

    /// Where a unit is, in words: `제5조(대금 지급) · 표 1 · 2행 3열`, `12번째 문단`.
    pub fn where_ko(&self, unit: usize) -> String {
        let Some(u) = self.units.get(unit) else { return String::new() };
        let mut parts: Vec<String> = Vec::new();
        if let Some(s) = u.section {
            parts.push(self.sections[s].clone());
        }
        match u.loc {
            Loc::Cell { table, row, col } => parts.push(format!("표 {} · {}행 {}열", table + 1, row + 1, col + 1)),
            Loc::Note(k) => parts.push(String::from(note_ko(k))),
            Loc::Para | Loc::Heading(_) => {
                if u.section.is_none() {
                    parts.push(format!("{}번째 문단", u.para_no.max(1)));
                }
            }
        }
        parts.join(" · ")
    }
}

pub fn note_ko(k: NoteKind) -> &'static str {
    match k {
        NoteKind::Footnote => "각주",
        NoteKind::Endnote => "미주",
        NoteKind::Header => "머리말",
        NoteKind::Footer => "꼬리말",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn labels() {
        assert_eq!(article_label("제5조(대금 지급) 갑은 을에게").as_deref(), Some("제5조(대금 지급)"));
        assert_eq!(article_label("제 12 조의2 (특례)").as_deref(), Some("제 12 조의2 (특례)"));
        assert_eq!(article_label("제3조항을 본다"), None);
        assert_eq!(article_label("제출한다"), None);
    }

    #[test]
    fn units_and_cuts() {
        let doc = crate::input::text_doc("제1조(목적)\n\n이 계약은\n제2조(대금)\n금 100원", false);
        let l = linearize(&doc, false);
        assert_eq!(l.text, "제1조(목적)\n이 계약은\n제2조(대금)\n금 100원");
        assert_eq!(l.units.len(), 4);
        assert_eq!(l.where_ko(1), "제1조(목적)");
        assert_eq!(l.cut_at(0), Some(0));
        assert_eq!(l.cut_at(l.units[1].start), Some(1));
        assert_eq!(l.cut_at(l.units[1].start - 1), Some(1));
        assert_eq!(l.cut_at(l.units[1].start + 1), None);
        assert_eq!(l.cut_at(l.text.len()), Some(4));
        assert_eq!(l.unit_at(l.units[1].end), Some(1));
        assert_eq!(l.unit_at(l.units[2].start), Some(2));
    }
}
