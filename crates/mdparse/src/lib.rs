//! CommonMark 0.31.2 and GitHub Flavored Markdown parser without dependencies.
//!
//! - [`parse`] turns Markdown into a [`Document`]: a tree of headings, paragraphs, lists,
//!   tables, quotes, code blocks and inline runs (emphasis, strong, code, links, images,
//!   strikethrough, math, footnote references), ready to be written out as Word or HWP.
//! - [`to_html`] (or [`markdown_to_html`]) renders the document the way the reference
//!   implementations do (cmark 0.31.2, cmark-gfm 0.29.0.gfm.14).
//! - [`runs`] flattens the inline content of one block into styled text runs.
//! - [`to_json`] dumps the tree.
//!
//! The block and inline algorithms are ports of cmark and cmark-gfm, kept linear on the
//! pathological inputs cmark tests (deep nesting, long emphasis and bracket chains), and
//! nothing recurses: a document nested 100,000 levels deep parses, renders and drops on a
//! small stack.
//!
//! [`Options::ai`] adds what answers from language models need: `$..$` math kept as TeX,
//! footnotes, and emphasis next to Korean, Chinese and Japanese text (`**굵게**는`), which
//! strict CommonMark does not recognize when the closing `**` follows punctuation.
#![no_std]
#![forbid(unsafe_code)]

extern crate alloc;
#[cfg(feature = "std")]
extern crate std;

mod block;
mod entity;
mod html;
mod inline;
mod json;
mod node;
mod runs;
mod scan;
mod unicode;
#[rustfmt::skip]
mod tables {
    pub mod casefold;
    pub mod cjk;
    pub mod entities;
    pub mod punct;
}

pub use html::to_html;
pub use json::to_json;
pub use node::{
    Align, Children, CodeBlock, Document, Event, FootnoteDefinition, FootnoteReference, Heading, Item, Link, List,
    ListKind, Math, MathDelimiter, NodeId, NodeKind, Table, TableCell, TableRow, Walk,
};
pub use runs::{Run, RunKind, runs};

use alloc::collections::BTreeMap;
use alloc::string::String;
use alloc::vec::Vec;

use node::{Arena, NIL};

/// The CommonMark specification version the parser follows.
pub const COMMONMARK_VERSION: &str = "0.31.2";

/// What to do with raw HTML (and dangerous link targets) when rendering HTML.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum RawHtml {
    /// Pass raw HTML through as written (the specification's behavior). Links keep any URL.
    #[default]
    Pass,
    /// Replace raw HTML with `<!-- raw HTML omitted -->` (cmark's safe mode) and blank
    /// `javascript:`, `vbscript:`, `file:` and non-image `data:` URLs. `<br>` is kept.
    Omit,
    /// Show raw HTML as text and blank dangerous URLs as in `Omit`. `<br>` is kept.
    Escape,
}

/// Parser and renderer options. Start from a preset and change fields:
///
/// ```
/// let opts = mdparse::Options { math: true, ..mdparse::Options::gfm() };
/// assert_eq!(mdparse::markdown_to_html("$a*b*c$", &opts), "<p><span class=\"math inline\">\\(a*b*c\\)</span></p>\n");
/// ```
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Options {
    /// GFM tables.
    pub tables: bool,
    /// GFM `~~strikethrough~~` (and `~single~`).
    pub strikethrough: bool,
    /// Only `~~double~~` tildes strike through (cmark-gfm's
    /// `CMARK_OPT_STRIKETHROUGH_DOUBLE_TILDE`): Korean answers use a single `~` for ranges,
    /// as in `14:00~16:00` and `1~3학년`, which `~single~` strikethrough would eat.
    pub strikethrough_double_tilde: bool,
    /// GFM bare links: `www.example.com`, `https://...`, `ftp://...`, `user@example.com`.
    pub autolinks: bool,
    /// A bare `www.` or `http(s)://` link ends before a CJK character written right after an
    /// ASCII character other than `/ ? = & # % + - _ .`, so the Korean particle in
    /// `www.example.com에서` or `(https://example.com)을` stays outside the link, while
    /// `https://ko.wikipedia.org/wiki/서울` and `?q=검색` keep their Korean. Not GFM.
    pub cjk_autolinks: bool,
    /// GFM task list items: `- [ ]` and `- [x]`.
    pub tasklists: bool,
    /// Footnotes: `[^1]` and `[^1]: text`.
    pub footnotes: bool,
    /// Math kept verbatim: `$..$`, `$$..$$`, `\(..\)` and `\[..\]`.
    pub math: bool,
    /// Emphasis delimiters next to CJK characters follow the CommonMark CJK-friendly
    /// amendment (tats-u), so `**강조**는` and `**"인용"**을` are bold.
    pub cjk_friendly: bool,
    /// GFM tag filter: `<script>`, `<style>`, `<iframe>`, ... are escaped in raw HTML output.
    pub tagfilter: bool,
    /// Render `<strong>` directly inside `<strong>` as one `<strong>`, as cmark-gfm (and
    /// so the GFM specification) does.
    pub gfm_strong: bool,
    /// Raw HTML and dangerous URL policy of the HTML renderer.
    pub raw_html: RawHtml,
}

impl Default for Options {
    fn default() -> Options {
        Options::commonmark()
    }
}

impl Options {
    /// Plain CommonMark 0.31.2, raw HTML passed through.
    pub const fn commonmark() -> Options {
        Options {
            tables: false,
            strikethrough: false,
            strikethrough_double_tilde: false,
            autolinks: false,
            cjk_autolinks: false,
            tasklists: false,
            footnotes: false,
            math: false,
            cjk_friendly: false,
            tagfilter: false,
            gfm_strong: false,
            raw_html: RawHtml::Pass,
        }
    }
    /// GitHub Flavored Markdown as its specification defines it: tables, strikethrough,
    /// autolinks, task lists and the tag filter.
    pub const fn gfm() -> Options {
        Options {
            tables: true,
            strikethrough: true,
            autolinks: true,
            tasklists: true,
            tagfilter: true,
            gfm_strong: true,
            ..Options::commonmark()
        }
    }
    /// For answers written by language models: GFM plus footnotes, math and CJK-friendly
    /// emphasis; only `~~double~~` tildes strike through, bare links stop before Korean
    /// particles, raw HTML is shown as text (except `<br>`) and dangerous URLs are blanked.
    pub const fn ai() -> Options {
        Options {
            footnotes: true,
            math: true,
            cjk_friendly: true,
            strikethrough_double_tilde: true,
            cjk_autolinks: true,
            raw_html: RawHtml::Escape,
            ..Options::gfm()
        }
    }
}

/// Parse Markdown into a [`Document`].
pub fn parse(input: &str, options: &Options) -> Document {
    let mut p = block::Parser::new(options, input.len());
    p.feed(input);
    p.finish();
    let block::Parser { mut arena, mut st, mut refmap, footnote_defs, .. } = p;

    // Leaf blocks with inline content, in document order.
    let mut leaves = Vec::new();
    let mut cur = 0u32;
    loop {
        if matches!(arena.kind(cur), NodeKind::Paragraph | NodeKind::Heading(_) | NodeKind::TableCell(_)) {
            leaves.push(cur);
        }
        match next_preorder(&arena, cur, 0) {
            Some(n) => cur = n,
            None => break,
        }
    }

    let mut ctx = inline::InlineCtx::new(options, &mut refmap);
    for &b in &leaves {
        let content = core::mem::take(&mut st[b as usize].content);
        inline::parse_inlines(&mut arena, &mut ctx, b, &content);
    }
    drop(st);
    if options.footnotes {
        number_footnotes(&mut arena, &footnote_defs);
    }
    arena.finish()
}

/// Parse and render HTML in one step.
pub fn markdown_to_html(input: &str, options: &Options) -> String {
    to_html(&parse(input, options), options)
}

/// The node after `cur` in document order within `root`'s subtree.
fn next_preorder(arena: &Arena, cur: u32, root: u32) -> Option<u32> {
    let f = arena.first(cur);
    if f != NIL {
        return Some(f);
    }
    let mut c = cur;
    while c != root {
        let n = arena.next(c);
        if n != NIL {
            return Some(n);
        }
        c = arena.parent(c);
        if c == NIL {
            return None;
        }
    }
    None
}

/// Number footnotes in the order of their first reference (cmark-gfm `process_footnotes`),
/// move the referenced definitions to the end of the document in that order, and drop the
/// rest (unreferenced definitions, and later definitions of a label already defined).
fn number_footnotes(arena: &mut Arena, defs: &[u32]) {
    let mut by_label: BTreeMap<Vec<u8>, u32> = BTreeMap::new();
    for &d in defs {
        if let NodeKind::FootnoteDefinition(f) = arena.kind(d) {
            if let Some(key) = inline::normalize_label(f.label.as_bytes()) {
                by_label.entry(key).or_insert(d);
            }
        }
    }
    let mut ordered: Vec<u32> = Vec::new();
    let mut cur = 0u32;
    loop {
        let mut next = next_preorder(arena, cur, 0);
        if let NodeKind::FootnoteReference(r) = arena.kind(cur) {
            let def = inline::normalize_label(r.label.as_bytes()).and_then(|k| by_label.get(&k).copied());
            if let Some(def) = def {
                let (label, number, index) = match arena.kind_mut(def) {
                    NodeKind::FootnoteDefinition(f) => {
                        if f.number == 0 {
                            ordered.push(def);
                            f.number = ordered.len() as u32;
                        }
                        f.references += 1;
                        (f.label.clone(), f.number, f.references)
                    }
                    _ => unreachable!(),
                };
                if let NodeKind::FootnoteReference(r) = arena.kind_mut(cur) {
                    r.label = label;
                    r.number = number;
                    r.index = index;
                }
            } else {
                // No definition: back to the text `[^label]`, merged into its neighbours.
                let mut text = String::from("[^");
                text.push_str(&r.label);
                text.push(']');
                let (prev, nx) = (arena.prev(cur), arena.next(cur));
                let target = if prev != NIL && matches!(arena.kind(prev), NodeKind::Text(_)) {
                    if let NodeKind::Text(t) = arena.kind_mut(prev) {
                        t.push_str(&text);
                    }
                    arena.unlink(cur);
                    prev
                } else {
                    *arena.kind_mut(cur) = NodeKind::Text(text);
                    cur
                };
                if nx != NIL && matches!(arena.kind(nx), NodeKind::Text(_)) {
                    let NodeKind::Text(t) = core::mem::replace(arena.kind_mut(nx), NodeKind::SoftBreak) else {
                        unreachable!()
                    };
                    if let NodeKind::Text(tt) = arena.kind_mut(target) {
                        tt.push_str(&t);
                    }
                    arena.unlink(nx);
                }
                next = next_preorder(arena, target, 0);
            }
        }
        match next {
            Some(n) => cur = n,
            None => break,
        }
    }
    for &d in defs {
        arena.unlink(d);
    }
    for &d in &ordered {
        arena.append(0, d);
    }
}
