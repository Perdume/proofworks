//! `aidoc`: AI answers to Hangul (`.hwpx`) and Word (`.docx`) documents.
//!
//! An answer from ChatGPT, Claude or Gemini pasted into Hangul or Word keeps
//! its `**`, `#` and `|---|` or loses its tables. This bundle reads the answer
//! — Markdown as a "copy" button gives it, or the HTML a browser puts on the
//! clipboard when the page is selected — into one document model, applies a
//! form (기본 / 보고서 / 공문, [`Form`]) and writes:
//!
//! - `.hwpx` with `hwpxwrite` and `.docx` with `docxwrite`, packed by `zipkit`
//!   (deflated; HWPX's `mimetype` first and stored);
//! - "깨끗한 글" ([`render::text`]): the text without Markdown symbols;
//! - a preview ([`render::preview`]) with the numbers the files will show.
//!
//! Markdown is parsed by `mdparse` with its AI options (GFM tables, task
//! lists, footnotes, `$..$` math kept as written, emphasis next to Korean).
//! Tables stay tables, code stays monospace, links keep their address after
//! the text.
#![deny(unsafe_code)]

extern crate alloc;

pub mod form;
pub mod html;
pub mod json;
pub mod md;
pub mod model;
pub mod render;
#[cfg(target_arch = "wasm32")]
mod wasm;

pub use form::{Fix, Form, Notes};
pub use model::{Align, Block, Doc, Inline, List, ListItem, Style, Table};

use alloc::string::{String, ToString};
use alloc::vec::Vec;

/// Containers (quotes, lists) nested deeper than this are folded into the
/// deepest one kept, so everything after reading may recurse.
pub const MAX_NEST: usize = 32;

/// What the input is.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Input {
    /// HTML when it looks like a web page fragment, Markdown otherwise.
    #[default]
    Auto,
    Markdown,
    Html,
}

/// Conversion options.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Options {
    pub form: Form,
    pub input: Input,
    /// 공문: close the body with "끝.".
    pub end_mark: bool,
    /// Print a link's address after its text: "누리집 (https://…)".
    pub link_urls: bool,
    /// 공문: fix dates, times, amounts, spacing and spelling as the `gongmun`
    /// engine says (each change is listed in [`Notes::fixes`]).
    pub fix_notation: bool,
    /// Document title (file properties and file name); empty: the first heading
    /// or line of the answer.
    pub title: String,
}

impl Default for Options {
    fn default() -> Options {
        Options {
            form: Form::Basic,
            input: Input::Auto,
            end_mark: true,
            link_urls: true,
            fix_notation: true,
            title: String::new(),
        }
    }
}

/// Whether text looks like an HTML fragment rather than Markdown.
pub fn looks_like_html(s: &str) -> bool {
    let t = s.trim_start_matches(|c: char| c.is_whitespace() || c == '\u{feff}');
    if !t.starts_with('<') {
        return false;
    }
    let low: String = t
        .chars()
        .take(4096)
        .collect::<String>()
        .to_ascii_lowercase();
    [
        "<!doctype",
        "<html",
        "<meta",
        "<body",
        "<!--startfragment",
        "<p",
        "<div",
        "<h1",
        "<h2",
        "<h3",
        "<ul",
        "<ol",
        "<table",
        "<span",
        "<pre",
        "<section",
        "<article",
        "<li",
        "<strong",
        "<b>",
        "<br",
    ]
    .iter()
    .any(|p| low.starts_with(p))
}

/// Read an answer into the model (no form applied).
pub fn read(src: &str, input: Input) -> Doc {
    let html = match input {
        Input::Html => true,
        Input::Markdown => false,
        Input::Auto => looks_like_html(src),
    };
    if html { html::read(src) } else { md::read(src) }
}

/// Read and apply the form: the document the files are written from.
pub fn convert(src: &str, opts: &Options) -> (Doc, Notes) {
    let mut doc = read(src, opts.input);
    let t = opts.title.trim();
    if !t.is_empty() {
        doc.title = String::from(t);
    }
    let sh = form::Shape {
        form: opts.form,
        end_mark: opts.end_mark,
        link_urls: opts.link_urls,
        fix_notation: opts.fix_notation,
    };
    let (mut doc, notes) = form::shape(doc, sh);
    form::boxes_in_numbered(&mut doc.blocks);
    (doc, notes)
}

/// Pack parts with zipkit: deflated, except parts marked stored (HWPX's
/// `mimetype`), in the order given, no extra fields, fixed 1980-01-01 time.
pub fn pack<'a>(parts: impl IntoIterator<Item = (&'a str, &'a [u8], bool)>) -> Vec<u8> {
    use zipkit::write::{FileOptions, Method, Writer};
    let mut w = Writer::new();
    for (name, data, compress) in parts {
        let opt = FileOptions {
            method: if compress {
                Method::Deflate(6)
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

/// The `.docx` file.
pub fn docx(doc: &Doc, opts: &Options) -> Vec<u8> {
    // addresses are in the text already (form::link_addresses)
    let parts = docxwrite::write(doc, &form::docx_options(opts.form, false));
    pack(
        parts
            .iter()
            .map(|p| (p.name.as_str(), p.data.as_slice(), p.compress)),
    )
}

/// The `.hwpx` file.
pub fn hwpx(doc: &Doc, opts: &Options) -> Vec<u8> {
    let parts = hwpxwrite::write(&model::to_hwpx(doc), &form::hwpx_options(opts.form, false));
    pack(
        parts
            .iter()
            .map(|p| (p.name.as_str(), p.data.as_slice(), p.compress)),
    )
}

/// The look the renderings use for these options.
pub fn look(opts: &Options) -> render::Look {
    render::Look { form: opts.form }
}

/// A title, at most 40 characters: the heading the answer opens with; else
/// the bold name in its opening sentence when headings follow ("요청하신
/// **2026학년도 봄 체육대회 운영 계획**을 정리했어요"); else the first
/// heading; else the first line.
pub fn guess_title(blocks: &[Block]) -> String {
    if let Some(Block::Paragraph(p)) = blocks.first() {
        if blocks.iter().any(|b| matches!(b, Block::Heading { .. })) {
            if let Some(t) = bold_name(p) {
                return t;
            }
        }
    }
    let mut first_para: Option<String> = None;
    let mut stack: Vec<&Block> = blocks.iter().rev().collect();
    while let Some(b) = stack.pop() {
        match b {
            Block::Heading { content, .. } => {
                let mut c = content.clone();
                form::strip_number(&mut c);
                let t = model::plain(&c);
                if !t.trim().is_empty() {
                    return clip(&t);
                }
            }
            Block::Paragraph(p) if first_para.is_none() => {
                let t = model::plain(p);
                if !t.trim().is_empty() {
                    first_para = Some(clip(&t));
                }
            }
            Block::Quote(bs) => stack.extend(bs.iter().rev()),
            Block::List(l) => {
                for it in l.items.iter().rev() {
                    stack.extend(it.blocks.iter().rev());
                }
            }
            _ => {}
        }
    }
    first_para.unwrap_or_default()
}

/// The first bold run of an opening sentence, when it reads as a name: 4 to
/// 40 letters, not a sentence itself.
fn bold_name(p: &[model::Inline]) -> Option<String> {
    let mut run = String::new();
    let mut started = false;
    for i in p {
        match i {
            model::Inline::Text { text, style } if style.bold && !style.code => {
                run.push_str(text);
                started = true;
            }
            _ if started => break,
            _ => {}
        }
    }
    let t: String = run.split_whitespace().collect::<Vec<_>>().join(" ");
    let letters = t.chars().filter(|c| c.is_alphanumeric()).count();
    let sentence =
        t.ends_with(['.', '!', '?', ':', '：']) || t.contains("니다") || t.contains("세요");
    if (4..=40).contains(&letters) && !sentence && t.chars().count() <= 40 {
        Some(t)
    } else {
        None
    }
}

fn clip(s: &str) -> String {
    let one: String = s.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut out: String = one.chars().take(40).collect();
    if one.chars().count() > 40 {
        out = String::from(out.trim_end());
        out.push('…');
    }
    out
}

/// A file name (without extension) from a title: characters Windows refuses
/// and control characters dropped; "AI 답변" when nothing is left.
pub fn file_stem(title: &str) -> String {
    let s: String = title
        .chars()
        .filter(|c| {
            !matches!(
                c,
                '\\' | '/' | ':' | '*' | '?' | '"' | '<' | '>' | '|' | '…'
            ) && !c.is_control()
        })
        .collect();
    let s = s.trim().trim_end_matches('.').trim();
    if s.is_empty() {
        String::from("AI 답변")
    } else {
        s.chars().take(40).collect()
    }
}

/// What a document holds, for the page's summary.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Summary {
    pub headings: u32,
    pub paragraphs: u32,
    pub lists: u32,
    pub items: u32,
    pub tables: u32,
    pub cells: u32,
    pub code_blocks: u32,
    pub quotes: u32,
    pub links: u32,
    pub characters: u32,
    /// Markdown symbols left in the text (`**`, `#` at a line start, backtick
    /// fences, `|---|`): high for an HTML clipboard that is really Markdown
    /// source shown in an editor, so the page reads the plain text instead.
    pub markdown_marks: u32,
}

/// Count what a document holds.
pub fn summary(doc: &Doc) -> Summary {
    let mut s = Summary::default();
    let mut stack: Vec<&Block> = doc.blocks.iter().collect();
    let mut texts: Vec<&[Inline]> = Vec::new();
    while let Some(b) = stack.pop() {
        match b {
            Block::Heading { content, .. } => {
                s.headings += 1;
                texts.push(content);
            }
            Block::Paragraph(p) | Block::Aligned { content: p, .. } => {
                s.paragraphs += 1;
                texts.push(p);
            }
            Block::List(l) => {
                s.lists += 1;
                s.items += l.items.len() as u32;
                for it in &l.items {
                    stack.extend(it.blocks.iter());
                }
            }
            Block::Table(t) => {
                s.tables += 1;
                for r in t.header.iter().chain(&t.rows) {
                    s.cells += r.len() as u32;
                    for c in r {
                        texts.push(c);
                    }
                }
            }
            Block::Quote(bs) => {
                s.quotes += 1;
                stack.extend(bs.iter());
            }
            Block::Code { text, .. } => {
                s.code_blocks += 1;
                s.characters += text.chars().count() as u32;
            }
            Block::Rule | Block::PageBreak | Block::Image(_) => {}
        }
    }
    for v in texts {
        let mut last_link: Option<&str> = None;
        for i in v {
            if let Inline::Text { text, style } = i {
                s.characters += text.chars().count() as u32;
                match style.link.as_deref() {
                    Some(l) if last_link != Some(l) => {
                        s.links += 1;
                        last_link = Some(l);
                    }
                    Some(_) => {}
                    None => last_link = None,
                }
                if !style.code {
                    s.markdown_marks += marks(text);
                }
            } else {
                last_link = None;
            }
        }
    }
    s
}

fn marks(t: &str) -> u32 {
    let mut n = t.matches("**").count() as u32 + t.matches("```").count() as u32;
    for line in t.split('\n') {
        let l = line.trim_start();
        if l.starts_with("# ") || l.starts_with("## ") || l.starts_with("### ") {
            n += 1;
        }
        if l.starts_with('|') && (l.contains("---") || l.contains(":--")) {
            n += 1;
        }
    }
    n
}

/// What the `gongmun` engine still finds in the 공문 text (items, "끝.",
/// 붙임, and the notation not fixed automatically), with the line and the
/// text it points at. Empty for the other forms.
pub fn gongmun_findings(text: &str, opts: &Options) -> Vec<Finding> {
    if opts.form != Form::Gongmun {
        return Vec::new();
    }
    let g = gongmun::Options {
        require_end: opts.end_mark,
        ..gongmun::Options::default()
    };
    gongmun::check(text, &g)
        .into_iter()
        .map(|f| {
            let line = text[..f.span.start.min(text.len())].matches('\n').count() as u32 + 1;
            Finding {
                rule: f.rule_id,
                advice: f.level == gongmun::Level::Advice,
                message: f.message,
                text: String::from(text.get(f.span.clone()).unwrap_or("")),
                fix: f.fix,
                line,
            }
        })
        .collect()
}

/// A finding of the `gongmun` engine in the 공문 text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Finding {
    pub rule: &'static str,
    /// A recommendation rather than a rule of the manual.
    pub advice: bool,
    pub message: String,
    /// The text it points at.
    pub text: String,
    pub fix: Option<String>,
    /// Line of the clean text, from 1.
    pub line: u32,
}

/// Everything the page shows for an answer, as JSON (see [`json::meta`]).
pub fn describe(src: &str, opts: &Options) -> String {
    let (doc, notes) = convert(src, opts);
    let look = look(opts);
    let text = render::text(&doc, look);
    let found = gongmun_findings(&text, opts);
    json::meta(
        &doc,
        &notes,
        &summary(&doc),
        &render::preview(&doc, look),
        &text,
        &found,
        opts,
    )
}

/// Version of this crate.
pub fn version() -> String {
    env!("CARGO_PKG_VERSION").to_string()
}
