//! Text files that wrap what was written in markup, which every student's file has alike: a
//! web page (the answers a learning platform exports, a page a word processor saved), Hangul's
//! XML file (`.hml`) and a Jupyter notebook (`.ipynb`). Their text is read as it is seen, the
//! markup left out. Files that only point to a document or pack one are told apart.

use crate::input::text_of;
use doctext::xml::{Event, Reader, XmlError};
use doctext::{Block, Doc, Note, NoteKind, Para, Table};

/// What a text file turns out to be.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Html,
    Hml,
    Notebook,
    /// A link to a document kept elsewhere (`.gdoc`, `.url`, `.webloc`).
    Link,
    /// A document in one XML file (Word 2003, flat ODT) or packed as mail (`.mht`, `.eml`).
    Packed,
}

/// Elements that only a web page starts with.
const PAGE: &str = "html head body meta link title";
/// Elements a piece of a web page starts with; it is one when the first is closed again, as
/// `<b>` at the head of a list in plain text is not.
const PIECE: &str = "p div span table ul ol dl h1 h2 h3 h4 h5 h6 b i u strong em font center a pre blockquote \
    section article main";

fn listed(names: &str, name: &str) -> bool {
    names.split_whitespace().any(|n| n == name)
}

fn after<'a>(s: &'a str, end: &str) -> Option<&'a str> {
    s.find(end).map(|i| &s[i + end.len()..])
}

fn starts_with_ci(s: &str, word: &str) -> bool {
    s.as_bytes().get(..word.len()).is_some_and(|x| x.eq_ignore_ascii_case(word.as_bytes()))
}

/// `word` (ASCII) in `s`, whatever the case.
fn find_ci(s: &str, word: &str) -> Option<usize> {
    s.as_bytes().windows(word.len()).position(|x| x.eq_ignore_ascii_case(word.as_bytes()))
}

/// The markup a text file is in, from its first tag or key; `None` for plain text.
pub fn kind(text: &str) -> Option<Kind> {
    let mut s = text.trim_start();
    if s.starts_with('{') {
        let has = |key: &str| s.contains(&format!("\"{key}\""));
        return if has("nbformat") && has("cells") {
            Some(Kind::Notebook)
        } else {
            (s.len() < 4096 && has("doc_id")).then_some(Kind::Link)
        };
    }
    if s.starts_with("[InternetShortcut]") {
        return Some(Kind::Link);
    }
    if !s.starts_with('<') {
        // mail: its headers end at the first empty line
        let headers = s.lines().take_while(|l| !l.is_empty()).take(200);
        let named = |name| headers.clone().any(|l| starts_with_ci(l, name));
        return (named("MIME-Version:") && named("Content-Type:")).then_some(Kind::Packed);
    }
    while s.starts_with("<?") || s.starts_with("<!") {
        if s.starts_with("<?mso-application") {
            return Some(Kind::Packed);
        }
        if starts_with_ci(s, "<!doctype html") {
            return Some(Kind::Html);
        }
        let end = [("<?", "?>"), ("<!--", "-->"), ("<!", ">")].iter().find(|x| s.starts_with(x.0))?.1;
        s = after(s, end)?.trim_start();
    }
    let name = s.strip_prefix('<')?.split(|c: char| c.is_whitespace() || c == '>' || c == '/').next()?;
    let lower = name.to_ascii_lowercase();
    match name {
        "HWPML" => Some(Kind::Hml),
        "office:document" | "w:wordDocument" | "pkg:package" => Some(Kind::Packed),
        "plist" if s.contains("<key>URL</key>") => Some(Kind::Link),
        _ if listed(PAGE, &lower) => Some(Kind::Html),
        _ if listed(PIECE, &lower) => find_ci(s, &format!("</{lower}>")).map(|_| Kind::Html),
        _ => None,
    }
}

/// What parts two pieces of text on a page; of several the last one here counts.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
enum Gap {
    #[default]
    None,
    Space,
    Line,
    Cell,
    Row,
}

#[derive(Default)]
struct Page {
    out: String,
    gap: Gap,
    /// Open `pre` elements: the line ends in them are kept.
    pre: usize,
    pictures: usize,
}

impl Page {
    fn part(&mut self, gap: Gap) {
        self.gap = self.gap.max(gap);
    }

    fn put(&mut self, c: char) {
        if c == '\n' && self.pre > 0 {
            return self.part(Gap::Line);
        }
        if c.is_whitespace() || c.is_control() {
            return self.part(Gap::Space);
        }
        if !self.out.is_empty() {
            match self.gap {
                Gap::None => {}
                Gap::Space => self.out.push(' '),
                Gap::Cell => self.out.push('\t'),
                Gap::Line | Gap::Row => self.out.push('\n'),
            }
        }
        self.gap = Gap::None;
        self.out.push(c);
    }

    fn text(&mut self, mut s: &str) {
        while let Some((before, rest)) = s.split_once('&') {
            before.chars().for_each(|c| self.put(c));
            let (c, used) = reference(rest).unwrap_or(('&', 0));
            self.put(c);
            s = &rest[used..];
        }
        s.chars().for_each(|c| self.put(c));
    }

    fn tag(&mut self, name: &str, close: bool) {
        match name {
            "td" | "th" if !close => self.part(Gap::Cell),
            "tr" | "table" | "caption" => self.part(Gap::Row),
            "img" => self.pictures += 1,
            "pre" => {
                self.pre = if close { self.pre.saturating_sub(1) } else { self.pre + 1 };
                self.part(Gap::Line);
            }
            "address" | "article" | "aside" | "blockquote" | "body" | "br" | "center" | "dd" | "details" | "dir"
            | "div" | "dl" | "dt" | "fieldset" | "figcaption" | "figure" | "footer" | "form" | "h1" | "h2" | "h3"
            | "h4" | "h5" | "h6" | "header" | "hr" | "legend" | "li" | "main" | "menu" | "nav" | "ol" | "option"
            | "p" | "section" | "summary" | "ul" => self.part(Gap::Line),
            _ => {}
        }
    }
}

/// The text a web page shows, a line per paragraph and the cells of a table row parted by
/// tabs, and how many pictures are on it. Its title is not on the page: a platform writes the
/// assignment's name there.
pub fn html(s: &str) -> (String, usize) {
    let mut page = Page::default();
    let mut s = s;
    // whether tags still end outside of quotes
    let mut quoted = true;
    while !s.is_empty() {
        let text = s.find('<').unwrap_or(s.len());
        page.text(&s[..text]);
        s = &s[text..];
        if s.starts_with("<!--") {
            s = after(&s[4..], "-->").unwrap_or("");
            continue;
        }
        if s.starts_with("<!") || s.starts_with("<?") {
            s = after(s, ">").unwrap_or("");
            continue;
        }
        let close = s.starts_with("</");
        let tag = s.get(1 + usize::from(close)..).unwrap_or("");
        if !tag.starts_with(|c: char| c.is_ascii_alphabetic()) {
            // `1 < 2`
            let sign = s.len().min(1);
            page.text(&s[..sign]);
            s = &s[sign..];
            continue;
        }
        let name = tag.split(|c: char| c.is_whitespace() || c == '>' || c == '/').next().unwrap_or("");
        let name = name.to_ascii_lowercase();
        // one that ends nowhere outside of its quotes ends at the next `>`, and so do all after
        // it: the rest of the page is looked through once
        let end = if quoted { tag_len(s) } else { None };
        quoted = end.is_some();
        s = &s[end.or_else(|| s.find('>').map(|i| i + 1)).unwrap_or(s.len())..];
        if !close && listed("script style title noscript template", &name) {
            s = &s[find_ci(s, &format!("</{name}")).unwrap_or(s.len())..];
        }
        page.tag(&name, close);
    }
    (page.out, page.pictures)
}

/// The length of the tag `s` starts with, to its `>`; one in a quoted value does not end it.
/// `None` when there is no other in the rest of the page.
fn tag_len(s: &str) -> Option<usize> {
    let (mut quote, mut value) = (None, false);
    for (i, b) in s.bytes().enumerate() {
        match b {
            _ if quote.is_some() => {
                if quote == Some(b) {
                    (quote, value) = (None, false);
                }
            }
            b'>' => return Some(i + 1),
            b'"' | b'\'' if value => quote = Some(b),
            b'=' => value = true,
            _ => value &= b.is_ascii_whitespace(),
        }
    }
    None
}

/// The names of the characters U+00A0 to U+00FF, then of the Greek letters from U+0391 (one
/// place is empty) and from U+03B1.
const LATIN: &str = "nbsp iexcl cent pound curren yen brvbar sect uml copy ordf laquo not shy reg macr deg plusmn sup2 \
    sup3 acute micro para middot cedil sup1 ordm raquo frac14 frac12 frac34 iquest Agrave Aacute Acirc Atilde Auml \
    Aring AElig Ccedil Egrave Eacute Ecirc Euml Igrave Iacute Icirc Iuml ETH Ntilde Ograve Oacute Ocirc Otilde Ouml \
    times Oslash Ugrave Uacute Ucirc Uuml Yacute THORN szlig agrave aacute acirc atilde auml aring aelig ccedil \
    egrave eacute ecirc euml igrave iacute icirc iuml eth ntilde ograve oacute ocirc otilde ouml divide oslash \
    ugrave uacute ucirc uuml yacute thorn yuml";
const GREEK_CAPITALS: &str = "Alpha Beta Gamma Delta Epsilon Zeta Eta Theta Iota Kappa Lambda Mu Nu Xi Omicron Pi Rho - \
    Sigma Tau Upsilon Phi Chi Psi Omega";
const GREEK: &str = "alpha beta gamma delta epsilon zeta eta theta iota kappa lambda mu nu xi omicron pi rho sigmaf \
    sigma tau upsilon phi chi psi omega";
const SIGNS: [(&str, char); 14] = [
    ("amp", '&'),
    ("lt", '<'),
    ("gt", '>'),
    ("quot", '"'),
    ("apos", '\''),
    ("lsquo", '‘'),
    ("rsquo", '’'),
    ("ldquo", '“'),
    ("rdquo", '”'),
    ("hellip", '…'),
    ("ndash", '–'),
    ("mdash", '—'),
    ("bull", '•'),
    ("rarr", '→'),
];

/// The character a reference stands for (`s` follows its `&`) and its length; `None` when the
/// `&` is an `&` (`Q&A;`). The names not known here are signs, not letters: a space.
fn reference(s: &str) -> Option<(char, usize)> {
    let semicolon = |used: usize| used + usize::from(s[used..].starts_with(';'));
    if let Some(n) = s.strip_prefix('#') {
        let (digits, radix) = n.strip_prefix(['x', 'X']).map_or((n, 10), |h| (h, 16));
        let len = digits.bytes().take_while(|b| char::from(*b).is_digit(radix)).count();
        let code = u32::from_str_radix(&digits[..len], radix).ok().and_then(char::from_u32);
        return (len > 0).then(|| (code.unwrap_or(' '), semicolon(s.len() - digits.len() + len)));
    }
    let len = s.bytes().take_while(u8::is_ascii_alphanumeric).count();
    if len < 2 || !s[len..].starts_with(';') {
        return s.starts_with("nbsp").then_some((' ', 4));
    }
    let name = &s[..len];
    let letter = [(LATIN, 0xA0), (GREEK_CAPITALS, 0x391), (GREEK, 0x3B1)].iter().find_map(|(names, first)| {
        let i = names.split_whitespace().position(|n| n == name)?;
        char::from_u32(first + i as u32)
    });
    let sign = SIGNS.iter().find(|x| x.0 == name).map(|x| x.1);
    Some((sign.or(letter).unwrap_or(' '), len + 1))
}

/// Hangul's XML file (HWPML): its paragraphs, tables, notes and page margins, and how many
/// pictures are in it. The letters are in `CHAR` elements only.
pub fn hml(s: &str) -> Result<(Vec<Block>, usize), XmlError> {
    let mut h = Hml { xml: Reader::new(s)?, tables: Vec::new(), pictures: 0 };
    let mut out = Vec::new();
    h.read(&mut out, &mut String::new(), false)?;
    Ok((out, h.pictures))
}

struct Hml<'a> {
    xml: Reader<'a>,
    /// The rows of the open tables.
    tables: Vec<Vec<Vec<String>>>,
    pictures: usize,
}

impl Hml<'_> {
    /// Reads to the end of the element last opened: the blocks in it into `out`, its letters
    /// into the paragraph around it (`line`); `letters` in a `CHAR` element.
    fn read(&mut self, out: &mut Vec<Block>, line: &mut String, letters: bool) -> Result<(), XmlError> {
        loop {
            let name = match self.xml.next()? {
                None | Some(Event::End) => return Ok(()),
                Some(Event::Text(t)) => {
                    if letters {
                        line.push_str(&t);
                    }
                    continue;
                }
                Some(Event::Start { local, .. }) => local,
            };
            let (mut inner, mut text) = (Vec::new(), String::new());
            match name {
                "CHAR" => self.read(out, line, true)?,
                "P" => {
                    self.read(&mut inner, &mut text, false)?;
                    out.push(Block::Para(Para { text, ..Para::default() }));
                    out.append(&mut inner);
                }
                "TABLE" => {
                    self.tables.push(Vec::new());
                    self.read(out, line, false)?;
                    let rows = self.tables.pop().unwrap_or_default();
                    out.push(Block::Table(Table { rows }));
                }
                "CELL" => {
                    self.read(&mut inner, &mut text, false)?;
                    let (notes, blocks) = inner.into_iter().partition(|b| matches!(b, Block::Note(_)));
                    match self.tables.last_mut().and_then(|t| t.last_mut()) {
                        Some(row) => row.push(text_of(&Doc { blocks, ..Doc::default() })),
                        None => out.extend(blocks),
                    }
                    out.extend::<Vec<Block>>(notes);
                }
                "HEADER" | "FOOTER" | "FOOTNOTE" | "ENDNOTE" => {
                    self.read(&mut inner, &mut text, false)?;
                    let kind = match name {
                        "HEADER" => NoteKind::Header,
                        "FOOTER" => NoteKind::Footer,
                        "FOOTNOTE" => NoteKind::Footnote,
                        _ => NoteKind::Endnote,
                    };
                    out.push(Block::Note(Note { kind, label: String::new(), blocks: inner }));
                }
                "HEAD" | "TAIL" | "HIDDENCOMMENT" => self.read(&mut inner, &mut text, false)?,
                _ => {
                    match name {
                        "TAB" => line.push('\t'),
                        "LINEBREAK" => line.push('\n'),
                        "NBSPACE" | "FWSPACE" => line.push(' '),
                        "HYPHEN" => line.push('-'),
                        "PICTURE" => self.pictures += 1,
                        "ROW" => self.tables.last_mut().into_iter().for_each(|t| t.push(Vec::new())),
                        _ => {}
                    }
                    self.read(out, line, false)?;
                }
            }
        }
    }
}

/// Deepest nesting read in a notebook.
const MAX_NESTING: usize = 256;

/// What was typed into the cells of a notebook, and how many pictures were pasted into them;
/// the outputs are the program's. `None` when the JSON is damaged.
pub fn notebook(s: &str) -> Option<(String, usize)> {
    let b = s.as_bytes();
    let (mut out, mut pictures) = (String::new(), 0);
    // The open objects, each with the key read last in it, and arrays (`None`).
    let mut open: Vec<Option<&str>> = Vec::new();
    let under = |open: &[Option<&str>], path: &[&str]| open.iter().flatten().eq(path);
    let mut i = 0;
    while let Some(&c) = b.get(i) {
        match c {
            b'"' => {
                let end = string_end(b, i)?;
                let raw = &s[i + 1..end];
                i = end + 1;
                if s[i..].trim_start().starts_with(':') {
                    *open.last_mut()?.as_mut()? = raw;
                } else if under(&open, &["cells", "source"])
                    // format 3, before 2015
                    || under(&open, &["worksheets", "cells", "source"])
                    || under(&open, &["worksheets", "cells", "input"])
                {
                    out.push_str(&unescape(raw)?);
                }
                continue;
            }
            b'{' | b'[' => {
                if open.len() == MAX_NESTING {
                    return None;
                }
                let object = c == b'{';
                if object && (under(&open, &["cells"]) || under(&open, &["worksheets", "cells"])) {
                    // a cell starts on a line of its own
                    if !out.is_empty() && !out.ends_with('\n') {
                        out.push('\n');
                    }
                }
                let depth = open.iter().flatten().count();
                if object && depth == 3 && under(&open[..open.len() - 1], &["cells", "attachments"]) {
                    pictures += 1;
                }
                open.push(object.then_some(""));
            }
            b'}' | b']' => {
                if open.pop()?.is_some() != (c == b'}') {
                    return None;
                }
                if open.is_empty() {
                    return s[i + 1..].trim().is_empty().then_some((out, pictures));
                }
            }
            _ => {}
        }
        i += 1;
    }
    None
}

/// Where the JSON string that opens at `at` closes.
fn string_end(b: &[u8], at: usize) -> Option<usize> {
    let mut i = at + 1;
    loop {
        match b.get(i)? {
            b'"' => return Some(i),
            b'\\' => i += 2,
            _ => i += 1,
        }
    }
}

/// A JSON string between its quotes.
fn unescape(raw: &str) -> Option<String> {
    let hex = |s: &str| s.get(..4).and_then(|h| u32::from_str_radix(h, 16).ok());
    let mut out = String::with_capacity(raw.len());
    let mut s = raw;
    while let Some((before, rest)) = s.split_once('\\') {
        out.push_str(before);
        let c = rest.chars().next()?;
        s = &rest[c.len_utf8()..];
        out.push(match c {
            '"' | '\\' | '/' => c,
            'n' => '\n',
            't' => '\t',
            'r' | 'b' | 'f' => ' ',
            'u' => {
                let mut code = hex(s)?;
                s = &s[4..];
                let low = s.strip_prefix("\\u").and_then(hex).filter(|n| (0xDC00..0xE000).contains(n));
                if let (0xD800..0xDC00, Some(low)) = (code, low) {
                    code = 0x10000 + ((code - 0xD800) << 10) + (low - 0xDC00);
                    s = &s[6..];
                }
                char::from_u32(code).unwrap_or('\u{fffd}')
            }
            _ => return None,
        });
    }
    out.push_str(s);
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn page(s: &str) -> String {
        html(s).0
    }

    #[test]
    fn what_a_page_shows() {
        // as Hangul and old editors write it: capitals, no end tags, spans inside words
        let hangul = "<P CLASS=HStyle0 STYLE='line-height:160%;'><SPAN STYLE='font-size:10.0pt'>가나</SPAN>다<P>라\n  마<BR>바&nbsp;사";
        assert_eq!(page(hangul), "가나다\n라 마\n바 사");
        assert_eq!(page("<a title=\"a > b\" href='x>y'>가</a> <a title=it's>나</a>"), "가 나");
        assert_eq!(page("<p>1 < 2 <!-- 가 > 나 --> 다</p><?php echo 1 ?>라<"), "1 < 2 다\n라<");
        assert_eq!(page("가<script>if (a < b) x = '<p>나</p>';</SCRIPT>다<title>라"), "가다");
        assert_eq!(page("<pre>가\n  나</pre>다\n라"), "가\n나\n다 라");
        let table = "<table><caption>표 1</caption><tr><td><p>가</p></td><td>나<br>다</td></tr><tr><th>라<th></th><th>마</table>바";
        assert_eq!(page(table), "표 1\n가\t나\n다\n라\t마\n바");
        assert_eq!(html("<img src=a><IMG src=b/>"), (String::new(), 2));
        // an attribute that never closes its quotes ends at the next `>`, and so do the tags after it
        assert_eq!(page("<p class=\"a>가</p>나<br title='b>다"), "가\n나\n다");
        assert_eq!(page("가<a b=\">\" <a b='>' 나<a"), "가\" ' 나");
    }

    #[test]
    fn references() {
        assert_eq!([LATIN, GREEK_CAPITALS, GREEK].map(|n| n.split_whitespace().count()), [96, 25, 25]);
        assert_eq!(page("caf&eacute; &yuml;&Alpha;&Rho;&Sigma;&Omega;&alpha;&sigma;&omega;"), "café ÿΑΡΣΩασω");
        assert_eq!(page("&#44032;&#xAC01;&#XAC02 &lt;p&gt; &quot;가&hellip;&quot;"), "가각갂 <p> \"가…\"");
        assert_eq!(page("가&there4;나&nbsp다 Q&A; R&D 라&마; &#99999999999;&#;끝&"), "가 나 다 Q&A; R&D 라&마; &#;끝&");
    }

    #[test]
    fn hangul_xml() {
        let p = |t: &str| format!("<P><TEXT>{t}</TEXT></P>");
        let list = |t: &str| format!("<PARALIST>{}</PARALIST>", p(&format!("<CHAR>{t}</CHAR>")));
        let caption = list("표 1");
        let table = |cells: &str| {
            format!("<TABLE><SHAPEOBJECT><CAPTION>{caption}</CAPTION></SHAPEOBJECT><ROW>{cells}</ROW></TABLE>")
        };
        let cell = |t: &str| format!("<CELL><PARALIST>{t}</PARALIST></CELL>");
        let inner = table(&(cell(&p("<CHAR>다</CHAR>")) + &cell(&p("<CHAR>라</CHAR>"))));
        let doc = |body: &str| format!("<?xml version=\"1.0\"?><HWPML><BODY><SECTION>{body}</SECTION></BODY></HWPML>");
        let note = format!("<FOOTNOTE>{}</FOOTNOTE>", list("주석"));
        let hidden = format!("<HIDDENCOMMENT>{}</HIDDENCOMMENT>", list("숨은 설명"));
        let body = [
            p(&format!("<CHAR>가<TAB/>나&amp;<LINEBREAK/>하<FWSPACE/>아</CHAR>{note}<CHAR>자</CHAR>")),
            p(&table(&(cell(&(p("<CHAR>마</CHAR>") + &p(&inner))) + &cell(&p("<PICTURE/><CHAR/>"))))),
            p(&format!("{hidden}<EQUATION><SCRIPT>x over y</SCRIPT></EQUATION>")),
        ];
        let (blocks, pictures) = hml(&doc(&body.concat())).unwrap();
        let text = text_of(&Doc { blocks, ..Doc::default() });
        let lines: Vec<&str> = text.lines().filter(|l| !l.trim().is_empty()).collect();
        assert_eq!(lines, ["가\t나&", "하 아자", "표 1", "마  표 1 다 라\t", "주석"]);
        assert_eq!(pictures, 1);
        assert!(hml(&doc(&"<P>".repeat(600))).is_err());
        assert!(hml("<HWPML><BODY>").is_err() && hml(&doc("&unknown;")).is_err());
    }

    #[test]
    fn notebooks() {
        let old = r#"{"nbformat": 3, "worksheets": [{"cells": [
            {"cell_type": "code", "input": ["print(1)\n", "가"], "outputs": [{"text": ["나"], "source": "다"}]},
            {"cell_type": "markdown", "source": "라\ud83d\ude00\t\"마\"\\"}]}]}"#;
        assert_eq!(notebook(old).unwrap(), (String::from("print(1)\n가\n라😀\t\"마\"\\"), 0));
        let pasted = r#"{"cells": [{"source": [], "attachments": {"a.png": {"image/png": "iVBO"}, "b.png": {}}}], "nbformat": 4}"#;
        assert_eq!(notebook(pasted).unwrap(), (String::new(), 2));
        for damaged in ["", "[", r#"{"cells": [}"#, r#"{"cells""#, "{} {}", r#"{"cells": [{"source": "\ud8"#, "1"] {
            assert_eq!(notebook(damaged), None, "{damaged}");
        }
        assert_eq!(notebook(&"[".repeat(1 << 20)), None);
    }
}
