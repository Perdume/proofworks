//! Two renderings of a shaped document besides the files:
//!
//! - [`preview`]: an HTML fragment for the page's "how it will look" pane, with
//!   the numbers and bullets the writers will produce for the form (no `<a href>`:
//!   nothing in the preview can be followed);
//! - [`text`]: "깨끗한 글" — the text without any Markdown symbol (`**`, `#`,
//!   `|`, backticks): paragraphs separated by a blank line, list items with
//!   their numbers or bullets, table cells separated by tabs (a paste into a
//!   spreadsheet keeps the columns), links as "text (address)".

use crate::form::{Form, bullet, capped_levels, number_label};
use crate::model::{Align, Block, Doc, Inline, Style};
use alloc::string::String;
use alloc::vec::Vec;
use core::fmt::Write;

/// What the renderings need to know. (Link addresses are in the shaped
/// document already, see [`crate::form::link_addresses`].)
#[derive(Clone, Copy, Debug)]
pub struct Look {
    pub form: Form,
}

struct Headings {
    on: bool,
    levels: Vec<u8>,
    next: usize,
    count: [u32; 6],
}

impl Headings {
    fn new(doc: &Doc, form: Form) -> Headings {
        Headings {
            on: form.heading_numbers(),
            levels: capped_levels(&doc.blocks).0,
            next: 0,
            count: [0; 6],
        }
    }
    /// Level (as shown) and label of the next heading.
    fn next(&mut self, level: u8) -> (u8, Option<String>) {
        if !self.on {
            return (level.clamp(1, 6), None);
        }
        let l = self.levels.get(self.next).copied().unwrap_or(1);
        self.next += 1;
        let k = (l - 1) as usize;
        self.count[k] += 1;
        for c in &mut self.count[k + 1..] {
            *c = 0;
        }
        (l, Some(number_label(true, k, self.count[k])))
    }
}

// ---------------------------------------------------------------- preview

/// The document as an HTML fragment (`<article class="page form-…">`).
pub fn preview(doc: &Doc, look: Look) -> String {
    let mut o = String::with_capacity(4096);
    let _ = write!(o, r#"<article class="page form-{}">"#, look.form.name());
    let mut h = Headings::new(doc, look.form);
    blocks_html(&mut o, &doc.blocks, look, &mut h, 0);
    o.push_str("</article>");
    o
}

fn esc(o: &mut String, s: &str) {
    for c in s.chars() {
        match c {
            '&' => o.push_str("&amp;"),
            '<' => o.push_str("&lt;"),
            '>' => o.push_str("&gt;"),
            '"' => o.push_str("&quot;"),
            c => o.push(c),
        }
    }
}

fn blocks_html(o: &mut String, blocks: &[Block], look: Look, h: &mut Headings, depth: usize) {
    for b in blocks {
        match b {
            Block::Heading { level, content } => {
                let (l, label) = h.next(*level);
                let _ = write!(o, "<h{l}>");
                if let Some(t) = label {
                    o.push_str(r#"<span class="no">"#);
                    esc(o, &t);
                    o.push_str("</span> ");
                }
                inlines_html(o, content, look);
                let _ = write!(o, "</h{l}>");
            }
            Block::Paragraph(p) => {
                o.push_str("<p>");
                inlines_html(o, p, look);
                o.push_str("</p>");
            }
            Block::List(l) => {
                let _ = write!(o, r#"<div class="list" data-depth="{depth}">"#);
                for (k, it) in l.items.iter().enumerate() {
                    let mark = if l.ordered {
                        number_label(
                            look.form.korean_numbers(),
                            depth,
                            l.start.saturating_add(k as u32),
                        )
                    } else {
                        String::from(bullet(depth))
                    };
                    o.push_str(r#"<div class="li"><span class="mk">"#);
                    esc(o, &mark);
                    o.push_str(r#"</span><div class="ib">"#);
                    let mut rest = &it.blocks[..];
                    if let Some(c) = it.checked {
                        let mark = if c { "☑" } else { "☐" };
                        // the box sits on the first line of the item, as in the documents
                        if let Some((Block::Paragraph(p), tail)) = it.blocks.split_first() {
                            let _ = write!(o, r#"<p><span class="task">{mark}</span>"#);
                            inlines_html(o, p, look);
                            o.push_str("</p>");
                            rest = tail;
                        } else {
                            let _ = write!(o, r#"<span class="task">{mark}</span>"#);
                        }
                    }
                    blocks_html(o, rest, look, h, depth + 1);
                    o.push_str("</div></div>");
                }
                o.push_str("</div>");
            }
            Block::Table(t) => {
                let cols = t
                    .header
                    .iter()
                    .chain(&t.rows)
                    .map(|r| r.len())
                    .max()
                    .unwrap_or(0)
                    .max(t.align.len());
                o.push_str(r#"<div class="tw"><table>"#);
                let row = |o: &mut String, r: &[Vec<Inline>], th: bool| {
                    o.push_str("<tr>");
                    for c in 0..cols {
                        let tag = if th { "th" } else { "td" };
                        let a = match t.align.get(c) {
                            Some(Align::Center) => r#" class="c""#,
                            Some(Align::Right) => r#" class="r""#,
                            _ => "",
                        };
                        let _ = write!(o, "<{tag}{a}>");
                        if let Some(cell) = r.get(c) {
                            inlines_html(o, cell, look);
                        }
                        let _ = write!(o, "</{tag}>");
                    }
                    o.push_str("</tr>");
                };
                if let Some(hd) = &t.header {
                    o.push_str("<thead>");
                    row(o, hd, true);
                    o.push_str("</thead>");
                }
                o.push_str("<tbody>");
                for r in &t.rows {
                    row(o, r, false);
                }
                o.push_str("</tbody></table></div>");
            }
            Block::Quote(bs) => {
                o.push_str("<blockquote>");
                blocks_html(o, bs, look, h, depth);
                o.push_str("</blockquote>");
            }
            Block::Code { lang, text } => {
                o.push_str("<pre");
                if !lang.is_empty() {
                    o.push_str(r#" data-lang=""#);
                    esc(o, lang);
                    o.push('"');
                }
                o.push_str("><code>");
                esc(o, text.strip_suffix('\n').unwrap_or(text));
                o.push_str("</code></pre>");
            }
            Block::Rule => o.push_str("<hr>"),
            Block::PageBreak => o.push_str(r#"<hr class="pb">"#),
            // not made by aidoc's readers
            Block::Aligned { content, .. } => {
                o.push_str("<p>");
                inlines_html(o, content, look);
                o.push_str("</p>");
            }
            Block::Image(_) => {}
        }
    }
}

fn inlines_html(o: &mut String, v: &[Inline], _look: Look) {
    let mut k = 0;
    while k < v.len() {
        match &v[k] {
            Inline::Break => {
                o.push_str("<br>");
                k += 1;
            }
            Inline::Text { style, .. } if style.link.is_some() => {
                // a link: consecutive runs with the same target
                let url = style.link.clone().unwrap_or_default();
                let mut j = k;
                o.push_str(r#"<span class="a" title=""#);
                esc(o, &url);
                o.push_str(r#"">"#);
                while j < v.len() {
                    match &v[j] {
                        Inline::Text { text: t, style: s }
                            if s.link.as_deref() == Some(url.as_str()) =>
                        {
                            run_html(o, t, s)
                        }
                        _ => break,
                    }
                    j += 1;
                }
                o.push_str("</span>");
                k = j;
            }
            Inline::Text { text, style } => {
                run_html(o, text, style);
                k += 1;
            }
        }
    }
}

fn run_html(o: &mut String, text: &str, s: &Style) {
    let tags: [(bool, &str); 7] = [
        (s.bold, "b"),
        (s.italic, "i"),
        (s.underline, "u"),
        (s.strike, "s"),
        (s.code, "code"),
        (s.superscript, "sup"),
        (s.subscript && !s.superscript, "sub"),
    ];
    for (on, t) in tags {
        if on {
            let _ = write!(o, "<{t}>");
        }
    }
    let mut first = true;
    for line in text.split('\n') {
        if !first {
            o.push_str("<br>");
        }
        first = false;
        esc(o, &line.replace('\r', ""));
    }
    for (on, t) in tags.iter().rev() {
        if *on {
            let _ = write!(o, "</{t}>");
        }
    }
}

// ---------------------------------------------------------------- clean text

/// The document as plain text without Markdown symbols.
pub fn text(doc: &Doc, look: Look) -> String {
    let mut lines: Vec<String> = Vec::new();
    let mut h = Headings::new(doc, look.form);
    blocks_text(&mut lines, &doc.blocks, look, &mut h, 0, "", true);
    while lines.last().is_some_and(|l| l.is_empty()) {
        lines.pop();
    }
    let mut s = lines.join("\n");
    s.push('\n');
    if s == "\n" {
        s.clear();
    }
    s
}

fn inline_text(v: &[Inline], _look: Look) -> String {
    let mut s = String::new();
    for i in v {
        match i {
            Inline::Break => s.push('\n'),
            Inline::Text { text, .. } => s.push_str(text),
        }
    }
    s.replace('\r', "")
}

/// Push `body` (which may hold line breaks) with `first` before its first line
/// and `rest` before the others.
fn push_lines(lines: &mut Vec<String>, body: &str, first: &str, rest: &str) {
    for (k, l) in body.split('\n').enumerate() {
        let mut s = String::from(if k == 0 { first } else { rest });
        s.push_str(l);
        lines.push(String::from(s.trim_end()));
    }
}

fn blocks_text(
    lines: &mut Vec<String>,
    blocks: &[Block],
    look: Look,
    h: &mut Headings,
    depth: usize,
    indent: &str,
    spaced: bool,
) {
    for (bi, b) in blocks.iter().enumerate() {
        if spaced && bi > 0 && lines.last().is_some_and(|l| !l.is_empty()) {
            lines.push(String::new());
        }
        match b {
            Block::Heading { level, content } => {
                let (_, label) = h.next(*level);
                let mut first = String::from(indent);
                if let Some(l) = label {
                    first.push_str(&l);
                    first.push(' ');
                }
                push_lines(lines, &inline_text(content, look), &first, indent);
            }
            Block::Paragraph(p) | Block::Aligned { content: p, .. } => {
                push_lines(lines, &inline_text(p, look), indent, indent)
            }
            Block::List(l) => {
                for (k, it) in l.items.iter().enumerate() {
                    let mark = if l.ordered {
                        number_label(
                            look.form.korean_numbers(),
                            depth,
                            l.start.saturating_add(k as u32),
                        )
                    } else {
                        String::from(bullet(depth))
                    };
                    let mut first = String::from(indent);
                    first.push_str(&mark);
                    first.push(' ');
                    if let Some(c) = it.checked {
                        first.push_str(if c { "☑ " } else { "☐ " });
                    }
                    let inner: String = core::iter::repeat_n(' ', first.chars().count()).collect();
                    let start = lines.len();
                    match it.blocks.first() {
                        Some(Block::Paragraph(p)) => {
                            push_lines(lines, &inline_text(p, look), &first, &inner);
                            if it.blocks.len() > 1 {
                                blocks_text(
                                    lines,
                                    &it.blocks[1..],
                                    look,
                                    h,
                                    depth + 1,
                                    &inner,
                                    false,
                                );
                            }
                        }
                        _ => {
                            lines.push(String::from(first.trim_end()));
                            blocks_text(lines, &it.blocks, look, h, depth + 1, &inner, false);
                        }
                    }
                    let _ = start;
                }
            }
            Block::Table(t) => {
                for row in t.header.iter().chain(&t.rows) {
                    let cells: Vec<String> = row
                        .iter()
                        .map(|c| inline_text(c, look).replace(['\n', '\t'], " "))
                        .collect();
                    let mut s = String::from(indent);
                    s.push_str(&cells.join("\t"));
                    lines.push(String::from(s.trim_end()));
                }
            }
            Block::Quote(bs) => {
                let mut inner = String::from(indent);
                inner.push_str("  ");
                blocks_text(lines, bs, look, h, depth, &inner, true);
            }
            Block::Code { text, .. } => {
                for l in text.strip_suffix('\n').unwrap_or(text).split('\n') {
                    let mut s = String::from(indent);
                    s.push_str(l);
                    lines.push(String::from(s.trim_end()));
                }
            }
            Block::Rule | Block::PageBreak | Block::Image(_) => {
                if lines.last().is_some_and(|l| !l.is_empty()) {
                    lines.push(String::new());
                }
            }
        }
    }
}
