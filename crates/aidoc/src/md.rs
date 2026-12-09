//! Markdown (an AI answer as typed or copied with a "copy" button) to the
//! document model, through `mdparse` with its AI options: GFM tables, task
//! lists, strikethrough, bare links, footnotes, `$..$` math kept as written,
//! and emphasis next to Korean text (`**굵게**는`). A single line break is
//! kept as a line break, as the chat pages show it (CommonMark would join the
//! lines).
//!
//! The tree is walked with `mdparse`'s event iterator and an explicit stack,
//! so a line of ten thousand `>` cannot overflow the stack; containers deeper
//! than [`crate::MAX_NEST`] are folded into the deepest one kept.

use crate::model::{Align, Block, Doc, Inline, List, ListItem, Style, Table};
use alloc::string::{String, ToString};
use alloc::vec::Vec;
use mdparse::{Document, Event, NodeId, NodeKind, RunKind};

enum Frame {
    /// The document, a quote, a list item or a footnote: a list of blocks.
    Blocks { kind: Holder, blocks: Vec<Block> },
    /// A list: its items.
    List {
        ordered: bool,
        start: u32,
        items: Vec<ListItem>,
    },
    /// A container past the nesting cap: its content goes to the frame below.
    Folded,
}

enum Holder {
    Root,
    Quote,
    Item(Option<bool>),
    Footnote(u32),
}

/// Parse Markdown into the model.
pub fn read(src: &str) -> Doc {
    let src = single_tildes(src);
    let md = mdparse::parse(&src, &mdparse::Options::ai());
    let mut stack: Vec<(NodeId, Frame)> = Vec::new();
    let mut nest = 0usize;
    let mut skip: Option<NodeId> = None;
    let mut footnotes = 0u32;
    for ev in md.walk() {
        match ev {
            Event::Enter(id) => {
                if skip.is_some() {
                    continue;
                }
                let frame = match md.kind(id) {
                    NodeKind::Document => Some(Frame::Blocks {
                        kind: Holder::Root,
                        blocks: Vec::new(),
                    }),
                    NodeKind::BlockQuote => Some(Frame::Blocks {
                        kind: Holder::Quote,
                        blocks: Vec::new(),
                    }),
                    NodeKind::Item(it) => Some(Frame::Blocks {
                        kind: Holder::Item(it.task),
                        blocks: Vec::new(),
                    }),
                    NodeKind::FootnoteDefinition(f) => Some(Frame::Blocks {
                        kind: Holder::Footnote(f.number),
                        blocks: Vec::new(),
                    }),
                    NodeKind::List(l) => Some(Frame::List {
                        ordered: l.ordered(),
                        start: l.start(),
                        items: Vec::new(),
                    }),
                    _ => None,
                };
                if let Some(f) = frame {
                    let folded =
                        nest >= crate::MAX_NEST && !matches!(md.kind(id), NodeKind::Document);
                    // An item inside a folded list still needs a frame of its own
                    // only when the list kept one; past the cap everything folds.
                    stack.push((id, if folded { Frame::Folded } else { f }));
                    if !folded {
                        nest += 1;
                    }
                    continue;
                }
                skip = Some(id);
                for b in leaf(&md, id) {
                    push_block(&mut stack, b);
                }
            }
            Event::Exit(id) => {
                if let Some(s) = skip {
                    if s == id {
                        skip = None;
                    }
                    continue;
                }
                let Some((top, _)) = stack.last() else {
                    continue;
                };
                if *top != id {
                    continue;
                }
                let (_, frame) = stack.pop().unwrap_or((id, Frame::Folded));
                match frame {
                    Frame::Folded => {}
                    Frame::Blocks {
                        kind: Holder::Root,
                        blocks,
                    } => {
                        return Doc {
                            title: crate::guess_title(&blocks),
                            blocks,
                        };
                    }
                    Frame::Blocks {
                        kind: Holder::Quote,
                        blocks,
                    } => {
                        nest -= 1;
                        push_block(&mut stack, Block::Quote(blocks));
                    }
                    Frame::Blocks {
                        kind: Holder::Item(checked),
                        blocks,
                    } => {
                        nest -= 1;
                        let item = ListItem { checked, blocks };
                        match stack
                            .iter_mut()
                            .rev()
                            .find(|(_, f)| !matches!(f, Frame::Folded))
                        {
                            Some((_, Frame::List { items, .. })) => items.push(item),
                            // a list item whose list was folded: its blocks go
                            // where the list's content goes
                            _ => {
                                for b in item.blocks {
                                    push_block(&mut stack, b);
                                }
                            }
                        }
                    }
                    Frame::Blocks {
                        kind: Holder::Footnote(n),
                        mut blocks,
                    } => {
                        nest -= 1;
                        footnotes += 1;
                        if footnotes == 1 {
                            push_block(&mut stack, Block::Rule);
                        }
                        let mark = Inline::Text {
                            text: footnote_label(n),
                            style: Style::default(),
                        };
                        match blocks.first_mut() {
                            Some(Block::Paragraph(p)) => p.insert(0, mark),
                            _ => blocks.insert(0, Block::Paragraph(alloc::vec![mark])),
                        }
                        for b in blocks {
                            push_block(&mut stack, b);
                        }
                    }
                    Frame::List {
                        ordered,
                        start,
                        items,
                    } => {
                        nest -= 1;
                        push_block(
                            &mut stack,
                            Block::List(List {
                                ordered,
                                start,
                                items,
                            }),
                        );
                    }
                }
            }
        }
    }
    Doc::default()
}

/// `[1] ` in front of a footnote's text.
fn footnote_label(n: u32) -> String {
    let mut s = String::from("[");
    s.push_str(&n.to_string());
    s.push_str("] ");
    s
}

/// Append a block to the innermost frame that holds blocks (a list frame
/// takes a stray block as a new item, which only happens past the cap).
fn push_block(stack: &mut [(NodeId, Frame)], b: Block) {
    for (_, f) in stack.iter_mut().rev() {
        match f {
            Frame::Folded => continue,
            Frame::Blocks { blocks, .. } => {
                blocks.push(b);
                return;
            }
            Frame::List { items, .. } => {
                match items.last_mut() {
                    Some(it) => it.blocks.push(b),
                    None => items.push(ListItem {
                        checked: None,
                        blocks: alloc::vec![b],
                    }),
                }
                return;
            }
        }
    }
}

/// A block without block children (an HTML block may give several).
fn leaf(md: &Document, id: NodeId) -> Vec<Block> {
    let one = match md.kind(id) {
        NodeKind::Paragraph => {
            let content = inlines(md, id);
            if content.is_empty() {
                return Vec::new();
            }
            Block::Paragraph(content)
        }
        NodeKind::Heading(h) => Block::Heading {
            level: h.level,
            content: inlines(md, id),
        },
        NodeKind::CodeBlock(c) => Block::Code {
            lang: c.language().to_string(),
            text: c.literal.clone(),
        },
        NodeKind::ThematicBreak => Block::Rule,
        NodeKind::HtmlBlock(h) => return html_block(h),
        NodeKind::Table(t) => Block::Table(table(md, id, &t.alignments)),
        _ => return Vec::new(),
    };
    alloc::vec![one]
}

/// A raw HTML block in an answer (a `<table>` some models write, a `<details>`):
/// read as HTML. A comment or an unknown tag alone gives nothing.
fn html_block(h: &str) -> Vec<Block> {
    crate::html::read(h).blocks
}

fn table(md: &Document, id: NodeId, aligns: &[mdparse::Align]) -> Table {
    let align = aligns
        .iter()
        .map(|a| match a {
            mdparse::Align::None => Align::None,
            mdparse::Align::Left => Align::Left,
            mdparse::Align::Center => Align::Center,
            mdparse::Align::Right => Align::Right,
        })
        .collect();
    let mut header = None;
    let mut rows = Vec::new();
    for row in md.children(id) {
        let NodeKind::TableRow(r) = md.kind(row) else {
            continue;
        };
        let cells: Vec<Vec<Inline>> = md.children(row).map(|c| inlines(md, c)).collect();
        if r.header && header.is_none() {
            header = Some(cells);
        } else {
            rows.push(cells);
        }
    }
    Table {
        align,
        header,
        rows,
    }
}

/// Inline tags written as raw HTML in an answer that change the look.
#[derive(Default, Clone, Copy)]
struct Raw {
    bold: u32,
    italic: u32,
    underline: u32,
    strike: u32,
    sup: u32,
    sub: u32,
    code: u32,
}

impl Raw {
    /// Apply `<b>`, `</b>`, ... ; `false` when the tag is not one of these.
    fn tag(&mut self, html: &str) -> bool {
        let t = html.trim();
        let Some(inner) = t.strip_prefix('<').and_then(|s| s.strip_suffix('>')) else {
            return false;
        };
        let (close, name) = match inner.strip_prefix('/') {
            Some(n) => (true, n),
            None => (false, inner),
        };
        let name: String = name
            .split([' ', '\t', '\n', '/'])
            .next()
            .unwrap_or("")
            .to_ascii_lowercase();
        let slot = match name.as_str() {
            "b" | "strong" => &mut self.bold,
            "i" | "em" | "cite" | "var" => &mut self.italic,
            "u" | "ins" => &mut self.underline,
            "s" | "del" | "strike" => &mut self.strike,
            "sup" => &mut self.sup,
            "sub" => &mut self.sub,
            "code" | "kbd" | "samp" | "tt" => &mut self.code,
            "span" | "mark" | "small" | "big" | "font" | "abbr" | "q" => return true,
            _ => return false,
        };
        if close {
            *slot = slot.saturating_sub(1);
        } else {
            *slot += 1;
        }
        true
    }
}

/// The inline content of a paragraph, heading or cell.
pub(crate) fn inlines(md: &Document, id: NodeId) -> Vec<Inline> {
    let mut out: Vec<Inline> = Vec::new();
    let mut raw = Raw::default();
    for r in mdparse::runs(md, id) {
        let link = r.link.and_then(|l| match md.kind(l) {
            NodeKind::Link(k) if !k.url.is_empty() => Some(k.url.clone()),
            _ => None,
        });
        let mut style = Style {
            bold: r.strong || raw.bold > 0,
            italic: r.emph || raw.italic > 0,
            underline: raw.underline > 0,
            strike: r.strike || raw.strike > 0,
            code: raw.code > 0,
            superscript: raw.sup > 0,
            subscript: raw.sub > 0 && raw.sup == 0,
            link,
        };
        let text = match r.kind {
            RunKind::Text => r.text,
            // math as written; display math on one line (`$$ … $$`)
            RunKind::Math => match md.kind(r.node) {
                NodeKind::Math(m) if m.display => {
                    let mut s = String::from("$$");
                    s.push_str(m.tex.trim());
                    s.push_str("$$");
                    s
                }
                _ => r.text,
            },
            RunKind::Code => {
                style.code = true;
                r.text
            }
            // a line break in the answer is a line break: ChatGPT, Claude and
            // Gemini show it as one, and Korean answers write `가.` items,
            // addresses and signatures line by line
            RunKind::SoftBreak => {
                out.push(Inline::Break);
                continue;
            }
            RunKind::HardBreak => {
                out.push(Inline::Break);
                continue;
            }
            RunKind::Image => {
                if style.link.is_none() {
                    if let NodeKind::Image(l) = md.kind(r.node) {
                        if l.url.starts_with("http://") || l.url.starts_with("https://") {
                            style.link = Some(l.url.clone());
                        }
                    }
                }
                image_text(&r.text)
            }
            RunKind::FootnoteReference => {
                style.superscript = true;
                style.subscript = false;
                let mut s = String::from("[");
                s.push_str(&r.text);
                s.push(']');
                s
            }
            RunKind::Html => {
                if raw.tag(&r.text) {
                    continue;
                }
                r.text
            }
        };
        // a bare link written against Korean text (`(www.a.kr)에서`): GFM takes
        // the particle into the link; cut it off as the chat pages do
        if let Some(l) = r.link {
            if let NodeKind::Link(k) = md.kind(l) {
                if k.autolink {
                    if let Some(cut) = autolink_end(&text) {
                        let rest = String::from(&text[cut..]);
                        let mut t = text;
                        t.truncate(cut);
                        let mut url =
                            String::from(&k.url[..k.url.len().saturating_sub(rest.len())]);
                        if !k.url.ends_with(rest.as_str()) {
                            url = k.url.clone();
                        }
                        style.link = Some(url);
                        let plain = Style {
                            link: None,
                            ..style.clone()
                        };
                        crate::model::push_text(&mut out, t, style);
                        crate::model::push_text(&mut out, rest, plain);
                        continue;
                    }
                }
            }
        }
        crate::model::push_text(&mut out, text, style);
    }
    crate::model::trim_inlines(&mut out);
    out
}

/// Where a bare link's address really ends when Korean text follows it with
/// no space: before the first Hangul letter that does not follow `/`, `=`,
/// `?`, `&`, `#`, `_`, `-` or `%` (a path or query in Hangul is kept), and
/// before an unmatched `)` or trailing punctuation in front of it.
pub fn autolink_end(text: &str) -> Option<usize> {
    let mut prev = ' ';
    let mut cut = None;
    for (k, c) in text.char_indices() {
        if is_hangul(c)
            && !matches!(prev, '/' | '=' | '?' | '&' | '#' | '_' | '-' | '%')
            && !is_hangul(prev)
        {
            cut = Some(k);
            break;
        }
        prev = c;
    }
    let mut end = cut?;
    loop {
        let head = &text[..end];
        let last = head.chars().next_back()?;
        let unmatched_paren = last == ')' && head.matches('(').count() < head.matches(')').count();
        if unmatched_paren
            || matches!(
                last,
                '.' | ',' | ';' | ':' | '!' | '?' | '\'' | '"' | '*' | '_' | '~'
            )
        {
            end -= last.len_utf8();
        } else {
            break;
        }
    }
    if end == 0 { None } else { Some(end) }
}

fn is_hangul(c: char) -> bool {
    matches!(c, '\u{ac00}'..='\u{d7a3}' | '\u{1100}'..='\u{11ff}' | '\u{3130}'..='\u{318f}')
}

/// `[그림: alt]` for an image (the file itself is not fetched).
pub(crate) fn image_text(alt: &str) -> String {
    let alt = alt.trim();
    let mut s = String::from("[그림");
    if !alt.is_empty() {
        s.push_str(": ");
        s.push_str(alt);
    }
    s.push(']');
    s
}

/// Escape every `~` that is not part of `~~`, outside code: Korean answers
/// write ranges with one tilde (`09:00~15:00`, `1~3학년`), and GFM reads two
/// of them as strikethrough (`~16:00 … 1~` struck out, the tildes gone).
/// `~~struck~~` stays strikethrough. A tilde right after `/` (an address
/// path, `/~user`) and tildes in fenced code blocks and code spans are kept.
pub fn single_tildes(src: &str) -> alloc::borrow::Cow<'_, str> {
    use alloc::borrow::Cow;
    if !src.contains('~') {
        return Cow::Borrowed(src);
    }
    let mut out = String::with_capacity(src.len() + 16);
    let mut fence: Option<(u8, usize)> = None;
    for line in src.split_inclusive('\n') {
        let t = line.trim_start_matches(' ');
        let indent = line.len() - t.len();
        let b = t.as_bytes();
        let run = |c: u8| b.iter().take_while(|&&x| x == c).count();
        if let Some((c, n)) = fence {
            out.push_str(line);
            if indent < 4
                && !b.is_empty()
                && b[0] == c
                && run(c) >= n
                && t[run(c)..].trim().is_empty()
            {
                fence = None;
            }
            continue;
        }
        if indent < 4 && !b.is_empty() && (b[0] == b'`' || b[0] == b'~') && run(b[0]) >= 3 {
            let c = b[0];
            if !(c == b'`' && t[run(c)..].contains('`')) {
                fence = Some((c, run(c)));
                out.push_str(line);
                continue;
            }
        }
        // outside fences: skip code spans (backtick runs of equal length)
        let lb = line.as_bytes();
        let mut i = 0;
        let mut seg = 0;
        while i < lb.len() {
            match lb[i] {
                b'`' => {
                    let n = lb[i..].iter().take_while(|&&x| x == b'`').count();
                    // find the closing run of the same length
                    let mut j = i + n;
                    let mut close = None;
                    while j < lb.len() {
                        if lb[j] == b'`' {
                            let m = lb[j..].iter().take_while(|&&x| x == b'`').count();
                            if m == n {
                                close = Some(j + m);
                                break;
                            }
                            j += m;
                        } else {
                            j += 1;
                        }
                    }
                    i = close.unwrap_or(i + n);
                }
                b'~' => {
                    let n = lb[i..].iter().take_while(|&&x| x == b'~').count();
                    let escaped = i > 0 && lb[i - 1] == b'\\';
                    let after_slash = i > 0 && lb[i - 1] == b'/';
                    if n == 1 && !escaped && !after_slash {
                        out.push_str(&line[seg..i]);
                        out.push_str("\\~");
                        seg = i + 1;
                    }
                    i += n;
                }
                _ => i += 1,
            }
        }
        out.push_str(&line[seg..]);
    }
    Cow::Owned(out)
}
