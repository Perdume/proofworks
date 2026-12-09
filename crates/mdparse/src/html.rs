//! HTML output in the format of cmark 0.31.2 and cmark-gfm (`html.c`, `table.c`, ...).

use alloc::string::String;

use crate::node::*;
use crate::scan::dangerous_url;
use crate::{Options, RawHtml};

/// `"`, `&`, `<` and `>` as entities (houdini `escape_html` without `secure`).
pub(crate) fn escape_html(out: &mut String, s: &str) {
    let mut last = 0;
    for (i, b) in s.bytes().enumerate() {
        let rep = match b {
            b'"' => "&quot;",
            b'&' => "&amp;",
            b'<' => "&lt;",
            b'>' => "&gt;",
            _ => continue,
        };
        out.push_str(&s[last..i]);
        out.push_str(rep);
        last = i + 1;
    }
    out.push_str(&s[last..]);
}

fn href_safe(b: u8) -> bool {
    b.is_ascii_alphanumeric()
        || matches!(
            b,
            b'!' | b'#'
                | b'$'
                | b'%'
                | b'('
                | b')'
                | b'*'
                | b'+'
                | b','
                | b'-'
                | b'.'
                | b'/'
                | b':'
                | b';'
                | b'='
                | b'?'
                | b'@'
                | b'_'
                | b'~'
        )
}

/// Percent-encode a URL for an attribute (houdini `escape_href`).
pub(crate) fn escape_href(out: &mut String, s: &str) {
    const HEX: &[u8; 16] = b"0123456789ABCDEF";
    for &b in s.as_bytes() {
        if href_safe(b) {
            out.push(b as char);
            continue;
        }
        match b {
            b'&' => out.push_str("&amp;"),
            b'\'' => out.push_str("&#x27;"),
            _ => {
                out.push('%');
                out.push(HEX[(b >> 4) as usize] as char);
                out.push(HEX[(b & 15) as usize] as char);
            }
        }
    }
}

fn cr(out: &mut String) {
    if !out.is_empty() && !out.ends_with('\n') {
        out.push('\n');
    }
}

fn is_html_space(c: u8) -> bool {
    crate::scan::is_ws(c)
}

/// cmark-gfm tagfilter `is_tag`.
fn is_tag(data: &[u8], name: &[u8]) -> bool {
    if data.len() < 3 || data[0] != b'<' {
        return false;
    }
    let mut i = 1;
    if data[i] == b'/' {
        i += 1;
    }
    let mut k = 0;
    while i < data.len() {
        if k == name.len() {
            break;
        }
        if data[i].to_ascii_lowercase() != name[k] {
            return false;
        }
        i += 1;
        k += 1;
    }
    if i == data.len() {
        return false;
    }
    if is_html_space(data[i]) || data[i] == b'>' {
        return true;
    }
    data[i] == b'/' && data.len() >= i + 2 && data[i + 1] == b'>'
}

const TAGFILTER: [&[u8]; 9] =
    [b"title", b"textarea", b"style", b"xmp", b"iframe", b"noembed", b"noframes", b"script", b"plaintext"];

fn filtered(data: &[u8]) -> bool {
    TAGFILTER.iter().any(|t| is_tag(data, t))
}

fn filter_html_block(out: &mut String, s: &str) {
    let b = s.as_bytes();
    let mut last = 0;
    for (i, &c) in b.iter().enumerate() {
        if c == b'<' && filtered(&b[i..]) {
            out.push_str(&s[last..i]);
            out.push_str("&lt;");
            last = i + 1;
        }
    }
    out.push_str(&s[last..]);
}

/// `<br>`, `<br/>`, `<br />` in any case: kept by the safe modes.
pub(crate) fn is_br(s: &str) -> bool {
    let b = s.as_bytes();
    if b.len() < 4 || !b[..3].eq_ignore_ascii_case(b"<br") || b[b.len() - 1] != b'>' {
        return false;
    }
    let mut mid = &b[3..b.len() - 1];
    if mid.last() == Some(&b'/') {
        mid = &mid[..mid.len() - 1];
    }
    mid.iter().all(|&c| is_html_space(c))
}

fn push_num(out: &mut String, n: u32) {
    let mut buf = [0u8; 10];
    let mut i = buf.len();
    let mut n = n;
    loop {
        i -= 1;
        buf[i] = b'0' + (n % 10) as u8;
        n /= 10;
        if n == 0 {
            break;
        }
    }
    for &c in &buf[i..] {
        out.push(c as char);
    }
}

struct Renderer<'a> {
    doc: &'a Document,
    opts: &'a Options,
    out: String,
    plain: Option<NodeId>,
    footnote_ix: u32,
    written_footnote_ix: u32,
    need_closing_table_body: bool,
    in_table_header: bool,
}

impl Renderer<'_> {
    fn url(&mut self, url: &str) {
        if self.opts.raw_html == RawHtml::Pass || !dangerous_url(url.as_bytes()) {
            escape_href(&mut self.out, url);
        }
    }

    fn footnote_backref(&mut self, def: NodeId) -> bool {
        if self.written_footnote_ix >= self.footnote_ix {
            return false;
        }
        self.written_footnote_ix = self.footnote_ix;
        let m = self.written_footnote_ix;
        let NodeKind::FootnoteDefinition(f) = self.doc.kind(def) else { return false };
        let out = &mut self.out;
        out.push_str("<a href=\"#fnref-");
        escape_href(out, &f.label);
        out.push_str("\" class=\"footnote-backref\" data-footnote-backref data-footnote-backref-idx=\"");
        push_num(out, m);
        out.push_str("\" aria-label=\"Back to reference ");
        push_num(out, m);
        out.push_str("\">\u{21A9}</a>");
        for i in 2..=f.references {
            out.push_str(" <a href=\"#fnref-");
            escape_href(out, &f.label);
            out.push('-');
            push_num(out, i);
            out.push_str("\" class=\"footnote-backref\" data-footnote-backref data-footnote-backref-idx=\"");
            push_num(out, m);
            out.push('-');
            push_num(out, i);
            out.push_str("\" aria-label=\"Back to reference ");
            push_num(out, m);
            out.push('-');
            push_num(out, i);
            out.push_str("\">\u{21A9}<sup class=\"footnote-ref\">");
            push_num(out, i);
            out.push_str("</sup></a>");
        }
        true
    }

    fn math(&mut self, m: &Math) {
        let out = &mut self.out;
        if m.display {
            out.push_str("<span class=\"math display\">\\[");
            escape_html(out, &m.tex);
            out.push_str("\\]</span>");
        } else {
            out.push_str("<span class=\"math inline\">\\(");
            escape_html(out, &m.tex);
            out.push_str("\\)</span>");
        }
    }

    fn node(&mut self, id: NodeId, entering: bool) {
        if self.plain == Some(id) {
            self.plain = None;
        }
        let doc = self.doc;
        let kind = doc.kind(id);
        if self.plain.is_some() {
            if entering {
                match kind {
                    NodeKind::Text(t) | NodeKind::Code(t) | NodeKind::HtmlInline(t) => escape_html(&mut self.out, t),
                    NodeKind::SoftBreak | NodeKind::HardBreak => self.out.push(' '),
                    NodeKind::Math(m) => escape_html(&mut self.out, &m.source()),
                    _ => {}
                }
            }
            return;
        }
        let opts = self.opts;
        match kind {
            NodeKind::Document => {}
            NodeKind::BlockQuote => {
                cr(&mut self.out);
                self.out.push_str(if entering { "<blockquote>\n" } else { "</blockquote>\n" });
            }
            NodeKind::List(l) => {
                if entering {
                    cr(&mut self.out);
                    match l.kind {
                        ListKind::Bullet(_) => self.out.push_str("<ul>\n"),
                        ListKind::Ordered { start: 1, .. } => self.out.push_str("<ol>\n"),
                        ListKind::Ordered { start, .. } => {
                            self.out.push_str("<ol start=\"");
                            push_num(&mut self.out, start);
                            self.out.push_str("\">\n");
                        }
                    }
                } else {
                    self.out.push_str(if l.ordered() { "</ol>\n" } else { "</ul>\n" });
                }
            }
            NodeKind::Item(it) => {
                if entering {
                    cr(&mut self.out);
                    self.out.push_str("<li>");
                    match it.task {
                        Some(true) => self.out.push_str("<input checked=\"\" disabled=\"\" type=\"checkbox\"> "),
                        Some(false) => self.out.push_str("<input disabled=\"\" type=\"checkbox\"> "),
                        None => {}
                    }
                } else {
                    self.out.push_str("</li>\n");
                }
            }
            NodeKind::Heading(h) => {
                if entering {
                    cr(&mut self.out);
                    self.out.push_str("<h");
                    self.out.push((b'0' + h.level) as char);
                    self.out.push('>');
                } else {
                    self.out.push_str("</h");
                    self.out.push((b'0' + h.level) as char);
                    self.out.push_str(">\n");
                }
            }
            NodeKind::CodeBlock(c) => {
                if !entering {
                    return;
                }
                cr(&mut self.out);
                if c.info.is_empty() {
                    self.out.push_str("<pre><code>");
                } else {
                    let end = c.info.bytes().position(is_html_space).unwrap_or(c.info.len());
                    self.out.push_str("<pre><code class=\"language-");
                    escape_html(&mut self.out, &c.info[..end]);
                    self.out.push_str("\">");
                }
                escape_html(&mut self.out, &c.literal);
                self.out.push_str("</code></pre>\n");
            }
            NodeKind::HtmlBlock(s) => {
                if !entering {
                    return;
                }
                cr(&mut self.out);
                match opts.raw_html {
                    RawHtml::Pass if opts.tagfilter => filter_html_block(&mut self.out, s),
                    RawHtml::Pass => self.out.push_str(s),
                    _ if is_br(s.trim_end()) => self.out.push_str("<br />"),
                    RawHtml::Omit => self.out.push_str("<!-- raw HTML omitted -->"),
                    RawHtml::Escape => {
                        self.out.push_str("<p>");
                        escape_html(&mut self.out, s.trim_end_matches('\n'));
                        self.out.push_str("</p>");
                    }
                }
                cr(&mut self.out);
            }
            NodeKind::ThematicBreak => {
                if entering {
                    cr(&mut self.out);
                    self.out.push_str("<hr />\n");
                }
            }
            NodeKind::Paragraph => {
                let parent = doc.parent(id);
                let tight = match parent.and_then(|p| doc.parent(p)).map(|g| doc.kind(g)) {
                    Some(NodeKind::List(l)) => l.tight,
                    _ => false,
                };
                if tight {
                    return;
                }
                if entering {
                    cr(&mut self.out);
                    self.out.push_str("<p>");
                } else {
                    if let Some(p) = parent {
                        if matches!(doc.kind(p), NodeKind::FootnoteDefinition(_)) && doc.next_sibling(id).is_none() {
                            self.out.push(' ');
                            self.footnote_backref(p);
                        }
                    }
                    self.out.push_str("</p>\n");
                }
            }
            NodeKind::Table(_) => {
                if entering {
                    cr(&mut self.out);
                    self.out.push_str("<table>");
                    self.need_closing_table_body = false;
                } else {
                    if self.need_closing_table_body {
                        cr(&mut self.out);
                        self.out.push_str("</tbody>");
                        cr(&mut self.out);
                    }
                    self.need_closing_table_body = false;
                    cr(&mut self.out);
                    self.out.push_str("</table>");
                    cr(&mut self.out);
                }
            }
            NodeKind::TableRow(r) => {
                if entering {
                    cr(&mut self.out);
                    if r.header {
                        self.in_table_header = true;
                        self.out.push_str("<thead>");
                        cr(&mut self.out);
                    } else if !self.need_closing_table_body {
                        self.out.push_str("<tbody>");
                        cr(&mut self.out);
                        self.need_closing_table_body = true;
                    }
                    self.out.push_str("<tr>");
                } else {
                    cr(&mut self.out);
                    self.out.push_str("</tr>");
                    if r.header {
                        cr(&mut self.out);
                        self.out.push_str("</thead>");
                        self.in_table_header = false;
                    }
                }
            }
            NodeKind::TableCell(c) => {
                if entering {
                    cr(&mut self.out);
                    self.out.push_str(if self.in_table_header { "<th" } else { "<td" });
                    match c.align {
                        Align::Left => self.out.push_str(" align=\"left\""),
                        Align::Center => self.out.push_str(" align=\"center\""),
                        Align::Right => self.out.push_str(" align=\"right\""),
                        Align::None => {}
                    }
                    self.out.push('>');
                } else {
                    self.out.push_str(if self.in_table_header { "</th>" } else { "</td>" });
                }
            }
            NodeKind::FootnoteDefinition(f) => {
                if entering {
                    if self.footnote_ix == 0 {
                        self.out.push_str("<section class=\"footnotes\" data-footnotes>\n<ol>\n");
                    }
                    self.footnote_ix += 1;
                    self.out.push_str("<li id=\"fn-");
                    escape_href(&mut self.out, &f.label);
                    self.out.push_str("\">\n");
                } else {
                    if self.footnote_backref(id) {
                        self.out.push('\n');
                    }
                    self.out.push_str("</li>\n");
                }
            }
            NodeKind::Text(t) => {
                if entering {
                    escape_html(&mut self.out, t);
                }
            }
            NodeKind::SoftBreak => {
                if entering {
                    self.out.push('\n');
                }
            }
            NodeKind::HardBreak => {
                if entering {
                    self.out.push_str("<br />\n");
                }
            }
            NodeKind::Code(t) => {
                if entering {
                    self.out.push_str("<code>");
                    escape_html(&mut self.out, t);
                    self.out.push_str("</code>");
                }
            }
            NodeKind::HtmlInline(t) => {
                if !entering {
                    return;
                }
                match opts.raw_html {
                    RawHtml::Pass if opts.tagfilter && filtered(t.as_bytes()) => {
                        self.out.push_str("&lt;");
                        self.out.push_str(&t[1..]);
                    }
                    RawHtml::Pass => self.out.push_str(t),
                    _ if is_br(t) => self.out.push_str("<br />"),
                    RawHtml::Omit => self.out.push_str("<!-- raw HTML omitted -->"),
                    RawHtml::Escape => escape_html(&mut self.out, t),
                }
            }
            NodeKind::Emph => self.out.push_str(if entering { "<em>" } else { "</em>" }),
            NodeKind::Strong => {
                let nested = opts.gfm_strong && doc.parent(id).is_some_and(|p| matches!(doc.kind(p), NodeKind::Strong));
                if !nested {
                    self.out.push_str(if entering { "<strong>" } else { "</strong>" });
                }
            }
            NodeKind::Strikethrough => self.out.push_str(if entering { "<del>" } else { "</del>" }),
            NodeKind::Link(l) => {
                if entering {
                    self.out.push_str("<a href=\"");
                    self.url(&l.url);
                    if !l.title.is_empty() {
                        self.out.push_str("\" title=\"");
                        escape_html(&mut self.out, &l.title);
                    }
                    self.out.push_str("\">");
                } else {
                    self.out.push_str("</a>");
                }
            }
            NodeKind::Image(l) => {
                if entering {
                    self.out.push_str("<img src=\"");
                    self.url(&l.url);
                    self.out.push_str("\" alt=\"");
                    self.plain = Some(id);
                } else {
                    if !l.title.is_empty() {
                        self.out.push_str("\" title=\"");
                        escape_html(&mut self.out, &l.title);
                    }
                    self.out.push_str("\" />");
                }
            }
            NodeKind::FootnoteReference(r) => {
                if entering {
                    let out = &mut self.out;
                    out.push_str("<sup class=\"footnote-ref\"><a href=\"#fn-");
                    escape_href(out, &r.label);
                    out.push_str("\" id=\"fnref-");
                    escape_href(out, &r.label);
                    if r.index > 1 {
                        out.push('-');
                        push_num(out, r.index);
                    }
                    out.push_str("\" data-footnote-ref>");
                    push_num(out, r.number);
                    out.push_str("</a></sup>");
                }
            }
            NodeKind::Math(m) => {
                if entering {
                    self.math(m);
                }
            }
        }
    }
}

/// Render a document as HTML, as cmark (CommonMark) or cmark-gfm (with GFM options) would.
pub fn to_html(doc: &Document, options: &Options) -> String {
    let mut r = Renderer {
        doc,
        opts: options,
        out: String::new(),
        plain: None,
        footnote_ix: 0,
        written_footnote_ix: 0,
        need_closing_table_body: false,
        in_table_header: false,
    };
    for ev in doc.walk() {
        match ev {
            Event::Enter(id) => r.node(id, true),
            Event::Exit(id) => r.node(id, false),
        }
    }
    if r.footnote_ix > 0 {
        r.out.push_str("</ol>\n</section>\n");
    }
    r.out
}
