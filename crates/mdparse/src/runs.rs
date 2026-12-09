//! Inline content flattened into styled runs, the shape word processors want.

use alloc::string::String;
use alloc::vec::Vec;

use crate::node::*;

/// What a [`Run`] holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RunKind {
    /// Text.
    Text,
    /// Inline code (`text` is the code).
    Code,
    /// Math; `text` is the TeX source with its delimiters. See [`NodeKind::Math`] on `node`.
    Math,
    /// A soft line break (`text` is `" "`): a space for word processors.
    SoftBreak,
    /// A hard line break (`text` is `"\n"`), also for raw `<br>`, `<br/>` and `<br />`
    /// (common in table cells of AI answers).
    HardBreak,
    /// An image; `text` is its alternative text, `node` the [`NodeKind::Image`].
    Image,
    /// A footnote reference; `text` is the footnote number.
    FootnoteReference,
    /// Raw inline HTML, as written.
    Html,
}

/// A piece of inline content with one style.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Run {
    /// What the run is.
    pub kind: RunKind,
    /// Its text (see [`RunKind`]).
    pub text: String,
    /// Inside `*emphasis*`.
    pub emph: bool,
    /// Inside `**strong**`.
    pub strong: bool,
    /// Inside `~~strikethrough~~`.
    pub strike: bool,
    /// The innermost enclosing [`NodeKind::Link`], if any.
    pub link: Option<NodeId>,
    /// The node the run comes from.
    pub node: NodeId,
}

/// The inline content of `block` (a paragraph, heading or table cell; any node works) as
/// runs in order. Adjacent text with the same style and link is merged.
///
/// ```
/// use mdparse::{Options, RunKind, parse, runs};
/// let doc = parse("Hello *wide* **world**", &Options::commonmark());
/// let p = doc.first_child(doc.root()).unwrap();
/// let r = runs(&doc, p);
/// assert_eq!(r.len(), 4);
/// assert_eq!((r[1].text.as_str(), r[1].emph), ("wide", true));
/// assert_eq!((r[3].text.as_str(), r[3].strong, r[3].kind), ("world", true, RunKind::Text));
/// ```
pub fn runs(doc: &Document, block: NodeId) -> Vec<Run> {
    let mut out: Vec<Run> = Vec::new();
    let (mut emph, mut strong, mut strike) = (0u32, 0u32, 0u32);
    let mut links: Vec<NodeId> = Vec::new();
    let mut skip: Option<NodeId> = None;
    for ev in doc.walk_from(block) {
        let (id, entering) = match ev {
            Event::Enter(id) => (id, true),
            Event::Exit(id) => (id, false),
        };
        if let Some(s) = skip {
            if s == id && !entering {
                skip = None;
            }
            continue;
        }
        let kind = doc.kind(id);
        let delta = |n: &mut u32| {
            if entering { *n += 1 } else { *n -= 1 }
        };
        let (rk, text) = match kind {
            NodeKind::Emph => {
                delta(&mut emph);
                continue;
            }
            NodeKind::Strong => {
                delta(&mut strong);
                continue;
            }
            NodeKind::Strikethrough => {
                delta(&mut strike);
                continue;
            }
            NodeKind::Link(_) => {
                if entering {
                    links.push(id);
                } else {
                    links.pop();
                }
                continue;
            }
            _ if !entering => continue,
            NodeKind::Text(t) => (RunKind::Text, t.clone()),
            NodeKind::Code(t) => (RunKind::Code, t.clone()),
            NodeKind::HtmlInline(t) if crate::html::is_br(t) => (RunKind::HardBreak, String::from("\n")),
            NodeKind::HtmlInline(t) => (RunKind::Html, t.clone()),
            NodeKind::SoftBreak => (RunKind::SoftBreak, String::from(" ")),
            NodeKind::HardBreak => (RunKind::HardBreak, String::from("\n")),
            NodeKind::Math(m) => (RunKind::Math, m.source()),
            NodeKind::Image(_) => {
                skip = Some(id);
                (RunKind::Image, doc.plain_text(id))
            }
            NodeKind::FootnoteReference(r) => {
                let mut s = String::new();
                let mut n = r.number;
                let mut digits = [0u8; 10];
                let mut i = digits.len();
                loop {
                    i -= 1;
                    digits[i] = b'0' + (n % 10) as u8;
                    n /= 10;
                    if n == 0 {
                        break;
                    }
                }
                for &d in &digits[i..] {
                    s.push(d as char);
                }
                (RunKind::FootnoteReference, s)
            }
            _ => continue,
        };
        let run = Run {
            kind: rk,
            text,
            emph: emph > 0,
            strong: strong > 0,
            strike: strike > 0,
            link: links.last().copied(),
            node: id,
        };
        if let Some(prev) = out.last_mut() {
            if prev.kind == RunKind::Text
                && run.kind == RunKind::Text
                && (prev.emph, prev.strong, prev.strike, prev.link) == (run.emph, run.strong, run.strike, run.link)
            {
                prev.text.push_str(&run.text);
                continue;
            }
        }
        out.push(run);
    }
    out
}
