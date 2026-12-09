//! HTML to the document model: what a browser puts on the clipboard when an AI
//! answer is selected on the page and copied (ChatGPT, Claude, Gemini, ...),
//! and raw HTML blocks inside a Markdown answer.
//!
//! A small forgiving tokenizer and tree builder (the implied end tags of `p`,
//! `li`, `td`, `tr`, ...), then a walk that keeps what a document needs:
//! headings, paragraphs, bold / italic / underline / strike / sup / sub /
//! code / links, lists with task boxes, tables (header row, alignment,
//! `colspan`), quotes, code blocks (the `<code>` inside a site's code box,
//! without its "copy" button and language bar), rules, images as `[그림: …]`
//! and KaTeX math as its TeX source. Scripts, styles, buttons, SVG and
//! `aria-hidden` parts are dropped.
//!
//! The tree is at most [`MAX_DEPTH`] elements deep (deeper tags are kept as
//! text containers of the deepest one), so the walk's recursion is bounded.

use crate::model::{
    Align, Block, Doc, Inline, List, ListItem, Style, Table, is_space, push_text, trim_inlines,
};
use alloc::string::{String, ToString};
use alloc::vec::Vec;

/// Deepest element nesting kept in the tree.
pub const MAX_DEPTH: usize = 48;

/// Read HTML into the model.
pub fn read(src: &str) -> Doc {
    let dom = Dom::parse(src);
    let mut f = Flow::default();
    Conv { dom: &dom }.flow(0, &Style::default(), &mut f, 0);
    f.flush();
    let blocks = f.blocks;
    Doc {
        title: crate::guess_title(&blocks),
        blocks,
    }
}

// ---------------------------------------------------------------- tree

enum Data {
    Element {
        name: String,
        attrs: Vec<(String, String)>,
    },
    Text(String),
}

struct Node {
    data: Data,
    children: Vec<u32>,
}

struct Dom {
    nodes: Vec<Node>,
}

const VOID: &[&str] = &[
    "area", "base", "br", "col", "embed", "hr", "img", "input", "link", "meta", "param", "source",
    "track", "wbr",
];
/// Content skipped entirely (raw text elements and things that are not text).
const RAW: &[&str] = &[
    "script", "style", "textarea", "title", "noscript", "template", "xmp", "iframe", "noembed",
];
/// Elements whose start closes an open `<p>`.
const CLOSES_P: &[&str] = &[
    "address",
    "article",
    "aside",
    "blockquote",
    "center",
    "details",
    "div",
    "dl",
    "fieldset",
    "figcaption",
    "figure",
    "footer",
    "form",
    "h1",
    "h2",
    "h3",
    "h4",
    "h5",
    "h6",
    "header",
    "hr",
    "main",
    "nav",
    "ol",
    "p",
    "pre",
    "section",
    "summary",
    "table",
    "ul",
];
/// Containers a `<p>` does not close across.
const P_SCOPE: &[&str] = &[
    "div",
    "li",
    "td",
    "th",
    "blockquote",
    "table",
    "ul",
    "ol",
    "section",
    "article",
    "details",
    "dd",
    "dt",
    "pre",
    "main",
    "header",
    "footer",
    "aside",
    "nav",
    "figure",
    "button",
];

impl Dom {
    fn parse(src: &str) -> Dom {
        let mut dom = Dom {
            nodes: alloc::vec![Node {
                data: Data::Text(String::new()),
                children: Vec::new()
            }],
        };
        // open elements: (name, node index; None past the depth cap)
        let mut open: Vec<(String, Option<u32>)> = Vec::new();
        let mut t = Tokenizer {
            s: src.as_bytes(),
            src,
            i: 0,
        };
        while let Some(tok) = t.next() {
            match tok {
                Tok::Text(text) => dom.text(&open, text),
                Tok::Start {
                    name,
                    attrs,
                    self_closing,
                } => {
                    if matches!(name.as_str(), "html" | "head" | "body") {
                        continue;
                    }
                    close_implied(&mut open, &name);
                    let depth = open.iter().filter(|(_, n)| n.is_some()).count();
                    let void = VOID.contains(&name.as_str())
                        || (self_closing && !is_html_container(&name));
                    let id = if depth < MAX_DEPTH || void {
                        let id = dom.nodes.len() as u32;
                        dom.nodes.push(Node {
                            data: Data::Element {
                                name: name.clone(),
                                attrs,
                            },
                            children: Vec::new(),
                        });
                        let parent = current(&open);
                        dom.nodes[parent as usize].children.push(id);
                        Some(id)
                    } else {
                        None
                    };
                    if !void {
                        open.push((name, id));
                    }
                }
                Tok::End(name) => {
                    if name == "br" {
                        // `</br>` is a line break, as browsers read it
                        let id = dom.nodes.len() as u32;
                        dom.nodes.push(Node {
                            data: Data::Element {
                                name: String::from("br"),
                                attrs: Vec::new(),
                            },
                            children: Vec::new(),
                        });
                        let parent = current(&open);
                        dom.nodes[parent as usize].children.push(id);
                        continue;
                    }
                    if let Some(k) = open.iter().rposition(|(n, _)| *n == name) {
                        open.truncate(k);
                    }
                }
            }
        }
        dom
    }

    fn text(&mut self, open: &[(String, Option<u32>)], text: String) {
        let parent = current(open) as usize;
        if let Some(&last) = self.nodes[parent].children.last() {
            if let Data::Text(t) = &mut self.nodes[last as usize].data {
                t.push_str(&text);
                return;
            }
        }
        let id = self.nodes.len() as u32;
        self.nodes.push(Node {
            data: Data::Text(text),
            children: Vec::new(),
        });
        self.nodes[parent].children.push(id);
    }

    fn name(&self, id: u32) -> Option<&str> {
        match &self.nodes[id as usize].data {
            Data::Element { name, .. } => Some(name),
            Data::Text(_) => None,
        }
    }

    fn attr(&self, id: u32, key: &str) -> Option<&str> {
        match &self.nodes[id as usize].data {
            Data::Element { attrs, .. } => attrs
                .iter()
                .find(|(k, _)| k == key)
                .map(|(_, v)| v.as_str()),
            Data::Text(_) => None,
        }
    }

    fn has_class(&self, id: u32, class: &str) -> bool {
        self.attr(id, "class")
            .is_some_and(|c| c.split_ascii_whitespace().any(|x| x == class))
    }

    /// First element named `name` under `id` (breadth first).
    fn find(&self, id: u32, pred: &dyn Fn(&Dom, u32) -> bool) -> Option<u32> {
        let mut queue: Vec<u32> = self.nodes[id as usize].children.clone();
        let mut k = 0;
        while k < queue.len() {
            let n = queue[k];
            k += 1;
            if pred(self, n) {
                return Some(n);
            }
            queue.extend_from_slice(&self.nodes[n as usize].children);
        }
        None
    }

    /// All the text under `id`, as written (for code and math).
    fn raw_text(&self, id: u32, out: &mut String) {
        let mut stack = alloc::vec![id];
        while let Some(n) = stack.pop() {
            match &self.nodes[n as usize].data {
                Data::Text(t) => out.push_str(t),
                Data::Element { name, .. } => {
                    if name == "br" {
                        out.push('\n');
                        continue;
                    }
                    if hidden(self, n) {
                        continue;
                    }
                    let kids = &self.nodes[n as usize].children;
                    stack.extend(kids.iter().rev());
                }
            }
        }
    }
}

fn current(open: &[(String, Option<u32>)]) -> u32 {
    open.iter().rev().find_map(|(_, n)| *n).unwrap_or(0)
}

fn is_html_container(name: &str) -> bool {
    // `<div/>` is a start tag in HTML; the slash only counts for foreign (SVG, MathML) elements
    !name.contains(':')
        && !matches!(
            name,
            "path" | "circle" | "rect" | "line" | "polyline" | "polygon" | "use" | "mspace"
        )
}

/// Close what a start tag implicitly ends (a simplified HTML tree builder).
fn close_implied(open: &mut Vec<(String, Option<u32>)>, name: &str) {
    let pop_to = |open: &mut Vec<(String, Option<u32>)>, targets: &[&str], stop: &[&str]| {
        for k in (0..open.len()).rev() {
            let n = open[k].0.as_str();
            if targets.contains(&n) {
                open.truncate(k);
                return;
            }
            if stop.contains(&n) {
                return;
            }
        }
    };
    if CLOSES_P.contains(&name) {
        pop_to(open, &["p"], P_SCOPE);
    }
    match name {
        "li" => pop_to(open, &["li"], &["ul", "ol", "table", "td", "th"]),
        "dt" | "dd" => pop_to(open, &["dt", "dd"], &["dl", "table"]),
        "tr" => pop_to(open, &["tr"], &["table"]),
        "td" | "th" => pop_to(open, &["td", "th"], &["tr", "table"]),
        "thead" | "tbody" | "tfoot" => pop_to(open, &["thead", "tbody", "tfoot"], &["table"]),
        "option" => pop_to(open, &["option"], &["select"]),
        _ => {}
    }
}

// ---------------------------------------------------------------- tokenizer

enum Tok {
    Start {
        name: String,
        attrs: Vec<(String, String)>,
        self_closing: bool,
    },
    End(String),
    Text(String),
}

struct Tokenizer<'a> {
    s: &'a [u8],
    src: &'a str,
    i: usize,
}

impl Tokenizer<'_> {
    fn next(&mut self) -> Option<Tok> {
        let s = self.s;
        if self.i >= s.len() {
            return None;
        }
        if s[self.i] != b'<' {
            let end = memchr(b'<', &s[self.i..]).map_or(s.len(), |k| self.i + k);
            let text = decode(&self.src[self.i..end]);
            self.i = end;
            return Some(Tok::Text(text));
        }
        let rest = &s[self.i..];
        if rest.starts_with(b"<!--") {
            self.i = find(s, self.i + 4, b"-->").map_or(s.len(), |k| k + 3);
            return self.next();
        }
        if rest.starts_with(b"<!") || rest.starts_with(b"<?") {
            self.i = memchr(b'>', rest).map_or(s.len(), |k| self.i + k + 1);
            return self.next();
        }
        if rest.len() > 2 && rest[1] == b'/' && rest[2].is_ascii_alphabetic() {
            let (name, after) = self.name(self.i + 2);
            self.i = memchr(b'>', &s[after..]).map_or(s.len(), |k| after + k + 1);
            return Some(Tok::End(name));
        }
        if rest.len() > 1 && rest[1].is_ascii_alphabetic() {
            let (name, mut j) = self.name(self.i + 1);
            let mut attrs = Vec::new();
            let mut self_closing = false;
            loop {
                while j < s.len() && (is_ws(s[j]) || (s[j] == b'/' && s.get(j + 1) != Some(&b'>')))
                {
                    j += 1;
                }
                if j >= s.len() {
                    break;
                }
                if s[j] == b'>' {
                    j += 1;
                    break;
                }
                if s[j] == b'/' {
                    self_closing = true;
                    j += 2;
                    break;
                }
                let a0 = j;
                while j < s.len() && !is_ws(s[j]) && !matches!(s[j], b'=' | b'>' | b'/') {
                    j += 1;
                }
                if j == a0 {
                    j += 1;
                    continue;
                }
                let key = self.src[a0..j].to_ascii_lowercase();
                let mut k = j;
                while k < s.len() && is_ws(s[k]) {
                    k += 1;
                }
                let mut val = String::new();
                if k < s.len() && s[k] == b'=' {
                    k += 1;
                    while k < s.len() && is_ws(s[k]) {
                        k += 1;
                    }
                    if k < s.len() && (s[k] == b'"' || s[k] == b'\'') {
                        let q = s[k];
                        let v0 = k + 1;
                        let v1 = memchr(q, &s[v0..]).map_or(s.len(), |e| v0 + e);
                        val = decode(&self.src[v0..v1]);
                        k = (v1 + 1).min(s.len());
                    } else {
                        let v0 = k;
                        while k < s.len() && !is_ws(s[k]) && s[k] != b'>' {
                            k += 1;
                        }
                        val = decode(&self.src[v0..k]);
                    }
                    j = k;
                }
                if !attrs.iter().any(|(a, _): &(String, String)| *a == key) {
                    attrs.push((key, val));
                }
            }
            self.i = j.min(s.len());
            if RAW.contains(&name.as_str()) && !self_closing {
                self.skip_raw(&name);
                return self.next();
            }
            return Some(Tok::Start {
                name,
                attrs,
                self_closing,
            });
        }
        // a `<` that starts no tag is text
        self.i += 1;
        Some(Tok::Text(String::from("<")))
    }

    /// Tag name at `i` (ASCII lower-cased) and the index after it.
    fn name(&self, i: usize) -> (String, usize) {
        let s = self.s;
        let mut j = i;
        while j < s.len() && !is_ws(s[j]) && !matches!(s[j], b'>' | b'/') {
            j += 1;
        }
        (self.src[i..j].to_ascii_lowercase(), j)
    }

    /// Skip to after `</name>` (case-insensitive).
    fn skip_raw(&mut self, name: &str) {
        let s = self.s;
        let mut k = self.i;
        while let Some(p) = memchr(b'<', &s[k..]) {
            let at = k + p;
            if s.get(at + 1) == Some(&b'/')
                && s.len() >= at + 2 + name.len()
                && s[at + 2..at + 2 + name.len()].eq_ignore_ascii_case(name.as_bytes())
            {
                self.i = memchr(b'>', &s[at..]).map_or(s.len(), |e| at + e + 1);
                return;
            }
            k = at + 1;
        }
        self.i = s.len();
    }
}

fn is_ws(b: u8) -> bool {
    matches!(b, b' ' | b'\t' | b'\n' | b'\r' | 0x0c)
}

fn memchr(b: u8, s: &[u8]) -> Option<usize> {
    s.iter().position(|&x| x == b)
}

fn find(s: &[u8], from: usize, pat: &[u8]) -> Option<usize> {
    if from >= s.len() {
        return None;
    }
    s[from..]
        .windows(pat.len())
        .position(|w| w == pat)
        .map(|k| from + k)
}

/// Character references in text and attribute values.
fn decode(s: &str) -> String {
    if !s.contains('&') {
        return String::from(s);
    }
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(k) = rest.find('&') {
        out.push_str(&rest[..k]);
        rest = &rest[k..];
        let end = rest[1..]
            .find(|c: char| !(c.is_ascii_alphanumeric() || c == '#'))
            .map(|e| e + 1);
        let (body, after) = match end {
            Some(e) if rest.as_bytes()[e] == b';' => (&rest[1..e], &rest[e + 1..]),
            _ => (
                &rest[1..end.unwrap_or(rest.len())],
                &rest[end.unwrap_or(rest.len())..],
            ),
        };
        let c = if let Some(num) = body.strip_prefix('#') {
            let v = if let Some(h) = num.strip_prefix('x').or_else(|| num.strip_prefix('X')) {
                u32::from_str_radix(h, 16).ok()
            } else {
                num.parse::<u32>().ok()
            };
            v.map(|v| match v {
                0 => '\u{fffd}',
                0x80..=0x9f => cp1252(v),
                _ => char::from_u32(v).unwrap_or('\u{fffd}'),
            })
        } else {
            named(body)
        };
        match c {
            Some(c) if !body.is_empty() => {
                out.push(c);
                rest = after;
            }
            _ => {
                out.push('&');
                rest = &rest[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

/// Numeric references 0x80..0x9F mean Windows-1252 characters (HTML's rule).
fn cp1252(v: u32) -> char {
    const T: [u16; 32] = [
        0x20AC, 0x81, 0x201A, 0x0192, 0x201E, 0x2026, 0x2020, 0x2021, 0x02C6, 0x2030, 0x0160,
        0x2039, 0x0152, 0x8D, 0x017D, 0x8F, 0x90, 0x2018, 0x2019, 0x201C, 0x201D, 0x2022, 0x2013,
        0x2014, 0x02DC, 0x2122, 0x0161, 0x203A, 0x0153, 0x9D, 0x017E, 0x0178,
    ];
    char::from_u32(T[(v - 0x80) as usize] as u32).unwrap_or('\u{fffd}')
}

/// The named references that turn up in copied pages.
fn named(n: &str) -> Option<char> {
    const T: &[(&str, char)] = &[
        ("amp", '&'),
        ("lt", '<'),
        ("gt", '>'),
        ("quot", '"'),
        ("apos", '\''),
        ("nbsp", '\u{a0}'),
        ("ensp", '\u{2002}'),
        ("emsp", '\u{2003}'),
        ("thinsp", '\u{2009}'),
        ("zwsp", '\u{200b}'),
        ("zwj", '\u{200d}'),
        ("zwnj", '\u{200c}'),
        ("shy", '\u{ad}'),
        ("copy", '©'),
        ("reg", '®'),
        ("trade", '™'),
        ("hellip", '…'),
        ("mdash", '—'),
        ("ndash", '–'),
        ("lsquo", '‘'),
        ("rsquo", '’'),
        ("sbquo", '‚'),
        ("ldquo", '“'),
        ("rdquo", '”'),
        ("bdquo", '„'),
        ("laquo", '«'),
        ("raquo", '»'),
        ("lsaquo", '‹'),
        ("rsaquo", '›'),
        ("bull", '•'),
        ("middot", '·'),
        ("times", '×'),
        ("divide", '÷'),
        ("deg", '°'),
        ("plusmn", '±'),
        ("minus", '−'),
        ("le", '≤'),
        ("ge", '≥'),
        ("ne", '≠'),
        ("asymp", '≈'),
        ("infin", '∞'),
        ("sum", '∑'),
        ("prod", '∏'),
        ("radic", '√'),
        ("larr", '←'),
        ("rarr", '→'),
        ("uarr", '↑'),
        ("darr", '↓'),
        ("harr", '↔'),
        ("lArr", '⇐'),
        ("rArr", '⇒'),
        ("hArr", '⇔'),
        ("sect", '§'),
        ("para", '¶'),
        ("dagger", '†'),
        ("Dagger", '‡'),
        ("permil", '‰'),
        ("prime", '′'),
        ("Prime", '″'),
        ("euro", '€'),
        ("yen", '¥'),
        ("pound", '£'),
        ("cent", '¢'),
        ("curren", '¤'),
        ("frac12", '½'),
        ("frac14", '¼'),
        ("frac34", '¾'),
        ("sup1", '¹'),
        ("sup2", '²'),
        ("sup3", '³'),
        ("micro", 'µ'),
        ("alpha", 'α'),
        ("beta", 'β'),
        ("gamma", 'γ'),
        ("delta", 'δ'),
        ("epsilon", 'ε'),
        ("theta", 'θ'),
        ("lambda", 'λ'),
        ("mu", 'μ'),
        ("pi", 'π'),
        ("sigma", 'σ'),
        ("tau", 'τ'),
        ("phi", 'φ'),
        ("omega", 'ω'),
        ("Delta", 'Δ'),
        ("Sigma", 'Σ'),
        ("Omega", 'Ω'),
        ("check", '✓'),
        ("cross", '✗'),
        ("star", '☆'),
        ("starf", '★'),
        ("iexcl", '¡'),
        ("iquest", '¿'),
        ("not", '¬'),
        ("ordf", 'ª'),
        ("ordm", 'º'),
        ("acute", '´'),
        ("uml", '¨'),
        ("cedil", '¸'),
        ("macr", '¯'),
        ("brvbar", '¦'),
    ];
    T.iter().find(|(k, _)| *k == n).map(|(_, c)| *c)
}

// ---------------------------------------------------------------- walk

/// Blocks being built and the paragraph being filled.
#[derive(Default)]
struct Flow {
    blocks: Vec<Block>,
    para: Vec<Inline>,
    /// A task box seen before any content (`<li><input type=checkbox>`).
    task: Option<bool>,
}

impl Flow {
    fn flush(&mut self) {
        let mut p = core::mem::take(&mut self.para);
        trim_inlines(&mut p);
        if !p.is_empty() {
            self.blocks.push(Block::Paragraph(p));
        }
    }

    fn block(&mut self, b: Block) {
        self.flush();
        self.blocks.push(b);
    }

    /// A code box's language label is a line of its own before the code on
    /// some sites (Claude): drop a paragraph that only names the language.
    fn drop_label(&mut self, lang: &str) {
        if lang.is_empty() {
            return;
        }
        let mut p = self.para.clone();
        trim_inlines(&mut p);
        let same = |v: &[Inline]| crate::model::plain(v).trim().eq_ignore_ascii_case(lang);
        if !p.is_empty() {
            if same(&p) {
                self.para.clear();
            }
            return;
        }
        if let Some(Block::Paragraph(last)) = self.blocks.last() {
            if same(last) {
                self.blocks.pop();
            }
        }
    }

    fn at_start(&self) -> bool {
        self.blocks.is_empty() && crate::model::plain(&self.para).trim().is_empty()
    }

    /// Text outside `<pre>`: runs of white space become one space, and none
    /// at the start of a line.
    fn text(&mut self, t: &str, style: &Style) {
        let mut s = String::with_capacity(t.len());
        let mut space = match self.para.last() {
            None | Some(Inline::Break) => true,
            Some(Inline::Text { text, .. }) => text.ends_with(is_space),
        };
        for c in t.chars() {
            if is_space(c) {
                if !space {
                    s.push(' ');
                    space = true;
                }
            } else {
                s.push(c);
                space = false;
            }
        }
        push_text(&mut self.para, s, style.clone());
    }
}

fn is_footnote_ref(dom: &Dom, id: u32) -> bool {
    dom.name(id) == Some("a")
        && (dom.attr(id, "data-footnote-ref").is_some()
            || dom.has_class(id, "footnote-ref")
            || dom.attr(id, "href").is_some_and(|h| {
                h.starts_with("#user-content-fn-") || h.starts_with("#fn-") || h.starts_with("#fn:")
            }))
}

fn is_footnotes(dom: &Dom, id: u32) -> bool {
    dom.attr(id, "data-footnotes").is_some() || dom.has_class(id, "footnotes")
}

/// Elements that carry no document text.
fn hidden(dom: &Dom, id: u32) -> bool {
    let Some(name) = dom.name(id) else {
        return false;
    };
    if matches!(
        name,
        "button" | "svg" | "select" | "canvas" | "object" | "video" | "audio" | "map" | "dialog"
    ) {
        return true;
    }
    if dom.attr(id, "aria-hidden") == Some("true") || dom.attr(id, "hidden").is_some() {
        return true;
    }
    if dom.has_class(id, "katex-html")
        || dom.has_class(id, "sr-only")
        || dom.has_class(id, "visually-hidden")
    {
        return true;
    }
    dom.attr(id, "style")
        .is_some_and(|s| style_has(s, "display", "none") || style_has(s, "visibility", "hidden"))
}

/// `prop: value` in an inline style (value compared as a prefix, lower-case).
fn style_has(style: &str, prop: &str, value: &str) -> bool {
    style_get(style, prop).is_some_and(|v| v.starts_with(value))
}

fn style_get(style: &str, prop: &str) -> Option<String> {
    for decl in style.split(';') {
        let mut kv = decl.splitn(2, ':');
        let k = kv.next()?.trim();
        if k.eq_ignore_ascii_case(prop) {
            return kv.next().map(|v| v.trim().to_ascii_lowercase());
        }
    }
    None
}

struct Conv<'a> {
    dom: &'a Dom,
}

impl Conv<'_> {
    /// The children of `id` into `f`, inline content with `style`.
    fn flow(&self, id: u32, style: &Style, f: &mut Flow, depth: usize) {
        let dom = self.dom;
        for &c in &dom.nodes[id as usize].children {
            match &dom.nodes[c as usize].data {
                Data::Text(t) => f.text(t, style),
                Data::Element { name, .. } => self.element(c, name, style, f, depth + 1),
            }
        }
    }

    fn element(&self, id: u32, name: &str, style: &Style, f: &mut Flow, depth: usize) {
        let dom = self.dom;
        if hidden(dom, id) {
            return;
        }
        if let Some(tex) = self.math(id, name) {
            push_text(&mut f.para, tex, style.clone());
            return;
        }
        let mut st = style.clone();
        if let Some(css) = dom.attr(id, "style") {
            if let Some(w) = style_get(css, "font-weight") {
                if w.starts_with("bold") || w.parse::<u32>().is_ok_and(|n| n >= 600) {
                    st.bold = true;
                }
            }
            if style_has(css, "font-style", "italic") {
                st.italic = true;
            }
            if let Some(d) =
                style_get(css, "text-decoration").or_else(|| style_get(css, "text-decoration-line"))
            {
                if d.contains("underline") {
                    st.underline = true;
                }
                if d.contains("line-through") {
                    st.strike = true;
                }
            }
        }
        match name {
            "br" => f.para.push(Inline::Break),
            "img" => {
                let alt = dom.attr(id, "alt").unwrap_or("");
                if let Some(src) = dom.attr(id, "src") {
                    if st.link.is_none()
                        && (src.starts_with("http://") || src.starts_with("https://"))
                    {
                        st.link = Some(String::from(src));
                    }
                }
                push_text(&mut f.para, crate::md::image_text(alt), st);
            }
            "input" => {
                if dom
                    .attr(id, "type")
                    .is_some_and(|t| t.eq_ignore_ascii_case("checkbox"))
                    && f.at_start()
                {
                    f.task = Some(dom.attr(id, "checked").is_some());
                }
            }
            "a" if is_footnote_ref(dom, id) => {
                // a footnote reference: "[1]" raised, as the Markdown reader writes it
                let mut n = String::new();
                dom.raw_text(id, &mut n);
                let n = n.trim().trim_start_matches('[').trim_end_matches(']');
                let s = Style {
                    superscript: true,
                    subscript: false,
                    link: None,
                    ..st
                };
                push_text(&mut f.para, alloc::format!("[{n}]"), s);
            }
            "a" if dom.attr(id, "data-footnote-backref").is_some()
                || dom.has_class(id, "footnote-backref") => {}
            "sup"
                if dom.nodes[id as usize].children.len() == 1
                    && dom.nodes[id as usize]
                        .children
                        .iter()
                        .all(|&c| is_footnote_ref(dom, c)) =>
            {
                self.flow(id, &st, f, depth);
            }
            "section" | "div" | "ol" if is_footnotes(dom, id) => self.footnotes(id, f, depth),
            "a" => {
                if let Some(h) = dom.attr(id, "href") {
                    let h = h.trim();
                    let low = h.to_ascii_lowercase();
                    if !h.is_empty() && !low.starts_with("javascript:") && !low.starts_with("data:")
                    {
                        st.link = Some(String::from(h));
                    }
                }
                self.flow(id, &st, f, depth);
            }
            "b" | "strong" => {
                st.bold = true;
                self.flow(id, &st, f, depth);
            }
            "i" | "em" | "cite" | "var" | "dfn" => {
                st.italic = true;
                self.flow(id, &st, f, depth);
            }
            "u" | "ins" => {
                st.underline = true;
                self.flow(id, &st, f, depth);
            }
            "s" | "del" | "strike" => {
                st.strike = true;
                self.flow(id, &st, f, depth);
            }
            "sup" => {
                st.superscript = true;
                st.subscript = false;
                self.flow(id, &st, f, depth);
            }
            "sub" => {
                st.subscript = !st.superscript;
                self.flow(id, &st, f, depth);
            }
            "code" | "kbd" | "samp" | "tt" => {
                st.code = true;
                let mut s = String::new();
                dom.raw_text(id, &mut s);
                // inline code: line breaks as spaces, as a browser shows it
                let s: String = s
                    .chars()
                    .map(|c| if c == '\n' || c == '\r' { ' ' } else { c })
                    .collect();
                push_text(&mut f.para, s, st);
            }
            "h1" | "h2" | "h3" | "h4" | "h5" | "h6" => {
                let level = name.as_bytes()[1] - b'0';
                let content = self.inline_only(id, &Style { bold: false, ..st }, depth);
                f.block(Block::Heading { level, content });
            }
            "ul" | "ol" | "menu" => {
                let l = self.list(id, name == "ol", depth);
                f.block(l);
            }
            "table" => self.table(id, depth, f),
            "pre" => {
                let has_table = dom
                    .find(id, &|d: &Dom, n: u32| d.name(n) == Some("table"))
                    .is_some();
                let has_code = dom
                    .find(id, &|d: &Dom, n: u32| d.name(n) == Some("code"))
                    .is_some();
                if has_table && !has_code {
                    // a site that wraps its tables in <pre> (Claude): a container
                    f.flush();
                    self.flow(id, &st, f, depth);
                    f.flush();
                } else {
                    let c = self.pre(id);
                    if let Block::Code { lang, .. } = &c {
                        f.drop_label(lang);
                    }
                    f.block(c);
                }
            }
            "blockquote" => {
                let mut inner = Flow::default();
                self.flow(id, &st, &mut inner, depth);
                inner.flush();
                if !inner.blocks.is_empty() {
                    f.block(Block::Quote(inner.blocks));
                }
            }
            "hr" => f.block(Block::Rule),
            "li" => {
                // an item outside a list: a list of one
                let item = self.item(id, &st, depth);
                f.block(Block::List(List {
                    ordered: false,
                    start: 1,
                    items: alloc::vec![item],
                }));
            }
            n if is_block(n) => {
                f.flush();
                self.flow(id, &st, f, depth);
                f.flush();
            }
            _ => self.flow(id, &st, f, depth),
        }
    }

    /// A footnotes section: a rule, then each note as "[n] text".
    fn footnotes(&self, id: u32, f: &mut Flow, depth: usize) {
        let dom = self.dom;
        let Some(ol) = (if dom.name(id) == Some("ol") {
            Some(id)
        } else {
            dom.find(id, &|d: &Dom, n: u32| d.name(n) == Some("ol"))
        }) else {
            return;
        };
        f.block(Block::Rule);
        let mut n = dom
            .attr(ol, "start")
            .and_then(|s| s.parse::<u32>().ok())
            .unwrap_or(1);
        for &li in &dom.nodes[ol as usize].children {
            if dom.name(li) != Some("li") {
                continue;
            }
            let mut inner = Flow::default();
            self.flow(li, &Style::default(), &mut inner, depth + 1);
            inner.flush();
            let mark = Inline::Text {
                text: alloc::format!("[{n}] "),
                style: Style::default(),
            };
            match inner.blocks.first_mut() {
                Some(Block::Paragraph(p)) => p.insert(0, mark),
                _ => inner.blocks.insert(0, Block::Paragraph(alloc::vec![mark])),
            }
            for b in inner.blocks {
                f.block(b);
            }
            n += 1;
        }
    }

    /// KaTeX / MathML: the TeX source in `$..$` (`$$..$$` for display math).
    fn math(&self, id: u32, name: &str) -> Option<String> {
        let dom = self.dom;
        let katex = dom.has_class(id, "katex")
            || dom.has_class(id, "katex-display")
            || dom.has_class(id, "katex-mathml");
        if !katex && name != "math" && name != "mjx-container" {
            return None;
        }
        let ann = dom.find(id, &|d: &Dom, n: u32| {
            d.name(n) == Some("annotation")
                && d.attr(n, "encoding")
                    .is_some_and(|e| e.eq_ignore_ascii_case("application/x-tex"))
        });
        let mut tex = String::new();
        match ann {
            Some(a) => dom.raw_text(a, &mut tex),
            None if name == "math" => {
                // MathML without TeX: its text, as the page reads aloud
                if let Some(alt) = dom.attr(id, "alttext") {
                    tex.push_str(alt);
                } else {
                    let mut s = String::new();
                    dom.raw_text(id, &mut s);
                    return Some(s.split_whitespace().collect::<Vec<_>>().join(" "));
                }
            }
            None => return None,
        }
        let tex = tex.trim();
        let display = dom.has_class(id, "katex-display")
            || dom.attr(id, "display").is_some_and(|d| d == "block")
            || dom
                .find(id, &|d: &Dom, n: u32| {
                    d.name(n) == Some("math") && d.attr(n, "display") == Some("block")
                })
                .is_some();
        let d = if display { "$$" } else { "$" };
        let mut s = String::from(d);
        s.push_str(tex);
        s.push_str(d);
        Some(s)
    }

    /// Inline content only: nested blocks become lines of the same paragraph.
    fn inline_only(&self, id: u32, style: &Style, depth: usize) -> Vec<Inline> {
        let mut f = Flow::default();
        self.flow(id, style, &mut f, depth);
        f.flush();
        let mut out = flatten(f.blocks);
        trim_inlines(&mut out);
        out
    }

    fn item(&self, id: u32, style: &Style, depth: usize) -> ListItem {
        let mut f = Flow::default();
        self.flow(id, style, &mut f, depth);
        f.flush();
        ListItem {
            checked: f.task,
            blocks: f.blocks,
        }
    }

    fn list(&self, id: u32, ordered: bool, depth: usize) -> Block {
        let dom = self.dom;
        let start = if ordered {
            dom.attr(id, "start")
                .and_then(|s| s.trim().parse::<u32>().ok())
                .unwrap_or(1)
        } else {
            1
        };
        let mut items: Vec<ListItem> = Vec::new();
        let mut loose = Flow::default();
        for &c in &dom.nodes[id as usize].children {
            match dom.name(c) {
                Some("li") if !hidden(dom, c) => {
                    flush_loose(&mut loose, &mut items);
                    items.push(self.item(c, &Style::default(), depth + 1));
                }
                Some(n) if matches!(n, "ul" | "ol") && !items.is_empty() && loose.at_start() => {
                    // a list right inside a list (some editors write this): the previous item's
                    let sub = self.list(c, n == "ol", depth + 1);
                    if let Some(last) = items.last_mut() {
                        last.blocks.push(sub);
                    }
                }
                Some(n) => self.element(c, n, &Style::default(), &mut loose, depth + 1),
                None => {
                    if let Data::Text(t) = &dom.nodes[c as usize].data {
                        loose.text(t, &Style::default());
                    }
                }
            }
        }
        flush_loose(&mut loose, &mut items);
        Block::List(List {
            ordered,
            start,
            items,
        })
    }

    /// A table (and its caption, as a bold paragraph before it).
    fn table(&self, id: u32, depth: usize, f: &mut Flow) {
        let dom = self.dom;
        // rows: tr children of the table and of its sections, in order
        let mut rows: Vec<(u32, bool)> = Vec::new();
        let mut caption: Option<Vec<Inline>> = None;
        for &c in &dom.nodes[id as usize].children {
            match dom.name(c) {
                Some("tr") => rows.push((c, false)),
                Some(s @ ("thead" | "tbody" | "tfoot")) => {
                    for &r in &dom.nodes[c as usize].children {
                        if dom.name(r) == Some("tr") {
                            rows.push((r, s == "thead"));
                        }
                    }
                }
                Some("caption") => {
                    caption = Some(self.inline_only(c, &Style::default(), depth + 1))
                }
                _ => {}
            }
        }
        let mut out_rows: Vec<Vec<Vec<Inline>>> = Vec::new();
        let mut aligns: Vec<Align> = Vec::new();
        let mut header = false;
        for (k, &(r, in_head)) in rows.iter().enumerate() {
            let mut cells = Vec::new();
            let mut all_th = true;
            for &c in &dom.nodes[r as usize].children {
                let Some(n) = dom.name(c) else { continue };
                if n != "td" && n != "th" {
                    continue;
                }
                all_th &= n == "th";
                let col = cells.len();
                let a = cell_align(dom, c);
                if a != Align::None && (aligns.len() <= col || aligns[col] == Align::None) {
                    if aligns.len() <= col {
                        aligns.resize(col + 1, Align::None);
                    }
                    aligns[col] = a;
                }
                cells.push(self.inline_only(c, &Style::default(), depth + 1));
                let span = dom
                    .attr(c, "colspan")
                    .and_then(|s| s.trim().parse::<usize>().ok())
                    .unwrap_or(1)
                    .clamp(1, 64);
                for _ in 1..span {
                    cells.push(Vec::new());
                }
            }
            if k == 0 {
                header = in_head || (all_th && !cells.is_empty());
            }
            out_rows.push(cells);
        }
        let cols = out_rows.iter().map(|r| r.len()).max().unwrap_or(0);
        aligns.resize(cols.max(aligns.len()), Align::None);
        let mut it = out_rows.into_iter();
        let head = if header { it.next() } else { None };
        if let Some(mut c) = caption.filter(|c| !c.is_empty()) {
            for i in c.iter_mut() {
                if let Inline::Text { style, .. } = i {
                    style.bold = true;
                }
            }
            f.block(Block::Paragraph(c));
        }
        f.block(Block::Table(Table {
            align: aligns,
            header: head,
            rows: it.collect(),
            ..Table::default()
        }));
    }

    fn pre(&self, id: u32) -> Block {
        let dom = self.dom;
        let code = dom.find(id, &|d: &Dom, n: u32| d.name(n) == Some("code"));
        let src = code.unwrap_or(id);
        let mut text = String::new();
        dom.raw_text(src, &mut text);
        if let Some(t) = text.strip_prefix('\n') {
            text = String::from(t);
        }
        let text = text.replace("\r\n", "\n").replace('\r', "\n");
        let mut text = text;
        if !text.is_empty() && !text.ends_with('\n') {
            text.push('\n');
        }
        let lang = [Some(src), Some(id)]
            .into_iter()
            .flatten()
            .find_map(|n| {
                dom.attr(n, "class")?
                    .split_ascii_whitespace()
                    .find_map(|c| {
                        c.strip_prefix("language-")
                            .or_else(|| c.strip_prefix("lang-"))
                            .map(|l| l.to_string())
                    })
            })
            .or_else(|| dom.attr(src, "data-language").map(|s| s.to_string()))
            .unwrap_or_default();
        Block::Code { lang, text }
    }
}

fn flush_loose(loose: &mut Flow, items: &mut Vec<ListItem>) {
    loose.flush();
    if loose.blocks.is_empty() {
        return;
    }
    let bs = core::mem::take(&mut loose.blocks);
    match items.last_mut() {
        Some(it) => it.blocks.extend(bs),
        None => items.push(ListItem {
            checked: None,
            blocks: bs,
        }),
    }
}

fn cell_align(dom: &Dom, id: u32) -> Align {
    let a = dom
        .attr(id, "align")
        .map(|s| s.trim().to_ascii_lowercase())
        .or_else(|| {
            dom.attr(id, "style")
                .and_then(|s| style_get(s, "text-align"))
        });
    match a.as_deref() {
        Some("left") | Some("start") => Align::Left,
        Some("center") | Some("middle") => Align::Center,
        Some("right") | Some("end") => Align::Right,
        _ => Align::None,
    }
}

fn is_block(n: &str) -> bool {
    matches!(
        n,
        "p" | "div"
            | "section"
            | "article"
            | "main"
            | "header"
            | "footer"
            | "aside"
            | "nav"
            | "figure"
            | "figcaption"
            | "address"
            | "center"
            | "details"
            | "summary"
            | "form"
            | "fieldset"
            | "legend"
            | "dl"
            | "dt"
            | "dd"
            | "caption"
            | "tr"
            | "td"
            | "th"
            | "thead"
            | "tbody"
            | "tfoot"
    )
}

/// Blocks as the content of one paragraph or cell: paragraphs on lines of
/// their own, list items with `• ` / `1. `, code as its lines.
pub(crate) fn flatten(blocks: Vec<Block>) -> Vec<Inline> {
    let mut out: Vec<Inline> = Vec::new();
    let mut stack: Vec<(Block, String)> = blocks
        .into_iter()
        .rev()
        .map(|b| (b, String::new()))
        .collect();
    while let Some((b, prefix)) = stack.pop() {
        let line = |out: &mut Vec<Inline>| {
            if !out.is_empty() {
                out.push(Inline::Break);
            }
        };
        match b {
            Block::Paragraph(v)
            | Block::Heading { content: v, .. }
            | Block::Aligned { content: v, .. } => {
                line(&mut out);
                if !prefix.is_empty() {
                    push_text(&mut out, prefix.clone(), Style::default());
                }
                out.extend(v);
            }
            Block::Code { text, .. } => {
                for l in text.trim_end_matches('\n').split('\n') {
                    line(&mut out);
                    push_text(
                        &mut out,
                        String::from(l),
                        Style {
                            code: true,
                            ..Style::default()
                        },
                    );
                }
            }
            Block::List(l) => {
                let mut n = l.start;
                let mut push: Vec<(Block, String)> = Vec::new();
                for it in l.items {
                    let mark = if l.ordered {
                        let mut s = n.to_string();
                        s.push_str(". ");
                        s
                    } else {
                        String::from("• ")
                    };
                    n = n.saturating_add(1);
                    let mut first = true;
                    for b in it.blocks {
                        let mut p = prefix.clone();
                        if first {
                            p.push_str(&mark);
                            first = false;
                        }
                        push.push((b, p));
                    }
                }
                stack.extend(push.into_iter().rev());
            }
            Block::Quote(bs) => stack.extend(bs.into_iter().rev().map(|b| (b, prefix.clone()))),
            Block::Table(t) => {
                for row in t.header.into_iter().chain(t.rows) {
                    line(&mut out);
                    for (k, c) in row.into_iter().enumerate() {
                        if k > 0 {
                            push_text(&mut out, String::from(" | "), Style::default());
                        }
                        out.extend(c);
                    }
                }
            }
            Block::Rule | Block::PageBreak | Block::Image(_) => {}
        }
    }
    out
}
