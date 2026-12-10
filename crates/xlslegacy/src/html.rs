//! HTML pages saved with an `.xls` name: what bank, school and government sites give as
//! "Excel download", and what Excel itself writes as "Web page".
//!
//! The page becomes **one sheet**, laid out as Excel lays out an HTML file it opens: every
//! top-level `<table>` in document order, one sheet row per `<tr>`, and each run of text
//! outside the tables (a title, an account number line, a footnote) as its own row in
//! column A. Blank lines are left out. `rowspan` and `colspan` place the cells after them
//! as a browser does, and each spanned cell is a merged range. A table inside a cell is
//! flattened into that cell's text (cells joined by a space, rows by a line break).
//!
//! A cell's text has HTML white space collapsed, `<br>` and block elements (`<p>`,
//! `<div>`, …) as line breaks, character references and the usual named entities decoded;
//! `&nbsp;` at the start or end of a cell is dropped like white space (a cell holding only
//! `&nbsp;` is empty), inside text it stays U+00A0.
//!
//! **Text stays text**: `0012345`, `010-1234-5678` and `10,000` are strings, as they are
//! written, unless the page says otherwise in Excel's own terms:
//! - `mso-number-format` (in the cell's `style`, or a `<style>` rule for its class or for
//!   `td`): `@` (`\@`) is text; any other format reads the text as a number (thousands
//!   commas, a currency sign, `%`, parentheses for negatives) or, for a date format, as a
//!   date (`2024-01-15`, `2024/01/15`, `2024.01.15`, with a time or without), and shows it
//!   through the format;
//! - Excel's attributes: `x:num` (the cell's number, or its text read as one), `x:str`,
//!   `x:bool`, `x:fmla` (the formula).
//!
//! The sheet is named by Excel's `<x:Name>` (inside `<x:ExcelWorksheet>`), else the
//! page's `<title>`, else `Sheet1`. Text in `<script>`, `<style>`, `<head>` and comments
//! is not shown. The character set comes from [`crate::text::sniff`].

use crate::text::{self, Charset};
use crate::{
    Builder, Cell, Error, Limits, NumFmt, Range, SheetInfo, SheetState, Source, Table, Value, Workbook, date,
    number_cell, text_cell,
};
use alloc::borrow::Cow;
use alloc::collections::BTreeMap;
use alloc::string::String;
use alloc::vec::Vec;

/// An HTML page ready to read.
pub(crate) struct Page {
    text: String,
    /// `mso-number-format` by class name, and the rule's position (later rules win).
    classes: BTreeMap<String, (usize, String)>,
    /// `mso-number-format` of a `td` rule.
    td_format: Option<String>,
}

/// Opens an HTML page from its bytes (character set worked out by
/// [`text::sniff`](crate::text::sniff)).
pub fn open(bytes: &[u8]) -> Result<Workbook, Error> {
    let (text, sniffed) = text::decode_sniffed(bytes);
    Ok(open_text_as(text, sniffed.charset))
}

/// Opens an HTML page that the caller has already decoded (for instance with the
/// workspace's `hanenc`).
pub fn open_text(text: &str) -> Workbook {
    open_text_as(String::from(text), Charset::Utf8)
}

fn open_text_as(text: String, charset: Charset) -> Workbook {
    let pre = prescan(&text);
    let name = pre.sheet_name.unwrap_or_else(|| String::from("Sheet1"));
    let page = Page { text, classes: pre.classes, td_format: pre.td_format };
    Workbook {
        sheets: alloc::vec![SheetInfo { name, state: SheetState::Visible, index: 0 }],
        src: Source::Html(page),
        date1904: false,
        charset,
    }
}

// ---------------------------------------------------------------------------------------
// Tokens

#[derive(Debug)]
enum Tok<'a> {
    Start {
        name: &'a str,
        attrs: Vec<(&'a str, Cow<'a, str>)>,
        self_closing: bool,
    },
    End {
        name: &'a str,
    },
    Text(&'a str),
    Comment(&'a str),
    /// The content of a raw text element (`<script>`, `<style>`, `<title>`, …).
    Raw {
        name: &'a str,
        body: &'a str,
    },
}

struct Lexer<'a> {
    s: &'a str,
    pos: usize,
}

fn is_ws(b: u8) -> bool {
    matches!(b, b' ' | b'\t' | b'\n' | b'\r' | 0x0C)
}

/// Position of `needle` (ASCII, lower case) in `hay` from `from`, any case.
fn find_ci(hay: &[u8], from: usize, needle: &[u8]) -> Option<usize> {
    let first = needle[0];
    let mut i = from;
    while i + needle.len() <= hay.len() {
        let off = hay[i..].iter().position(|&b| b.to_ascii_lowercase() == first)?;
        i += off;
        if i + needle.len() <= hay.len() && hay[i..i + needle.len()].eq_ignore_ascii_case(needle) {
            return Some(i);
        }
        i += 1;
    }
    None
}

fn find(hay: &[u8], from: usize, needle: &[u8]) -> Option<usize> {
    let first = needle[0];
    let mut i = from;
    while i + needle.len() <= hay.len() {
        let off = hay[i..].iter().position(|&b| b == first)?;
        i += off;
        if i + needle.len() <= hay.len() && &hay[i..i + needle.len()] == needle {
            return Some(i);
        }
        i += 1;
    }
    None
}

const RAW: [&str; 6] = ["script", "style", "title", "textarea", "xmp", "xml"];

impl<'a> Lexer<'a> {
    fn new(s: &'a str) -> Lexer<'a> {
        Lexer { s, pos: 0 }
    }

    /// Moves `pos` to a char boundary at or after `i`.
    fn boundary(&self, mut i: usize) -> usize {
        while i < self.s.len() && !self.s.is_char_boundary(i) {
            i += 1;
        }
        i.min(self.s.len())
    }

    fn next(&mut self) -> Option<Tok<'a>> {
        let b = self.s.as_bytes();
        if self.pos >= b.len() {
            return None;
        }
        let start = self.pos;
        if b[start] != b'<' {
            let end = b[start..].iter().position(|&c| c == b'<').map_or(b.len(), |p| start + p);
            self.pos = end;
            return Some(Tok::Text(&self.s[start..end]));
        }
        let rest = &b[start..];
        if rest.starts_with(b"<!--") {
            let end = find(b, start + 4, b"-->");
            let (body_end, next) = match end {
                Some(e) => (e, e + 3),
                None => (b.len(), b.len()),
            };
            self.pos = next;
            return Some(Tok::Comment(&self.s[start + 4..body_end.max(start + 4)]));
        }
        if rest.len() >= 2 && (rest[1] == b'!' || rest[1] == b'?') {
            let end = b[start..].iter().position(|&c| c == b'>').map_or(b.len(), |p| start + p + 1);
            self.pos = end;
            return Some(Tok::Comment(""));
        }
        let closing = rest.len() >= 2 && rest[1] == b'/';
        let name_at = start + if closing { 2 } else { 1 };
        if !b.get(name_at).is_some_and(u8::is_ascii_alphabetic) {
            // a lone '<' is text
            let end = b[start + 1..].iter().position(|&c| c == b'<').map_or(b.len(), |p| start + 1 + p);
            self.pos = end;
            return Some(Tok::Text(&self.s[start..end]));
        }
        let mut i = name_at;
        while i < b.len() && !is_ws(b[i]) && b[i] != b'>' && b[i] != b'/' {
            i += 1;
        }
        let i = self.boundary(i);
        let name = &self.s[name_at..i];
        if closing {
            let end = b[i..].iter().position(|&c| c == b'>').map_or(b.len(), |p| i + p + 1);
            self.pos = end;
            return Some(Tok::End { name });
        }
        // attributes
        let mut attrs = Vec::new();
        let mut j = i;
        let mut self_closing = false;
        loop {
            while j < b.len() && (is_ws(b[j]) || b[j] == b'/') {
                if b[j] == b'/' && b.get(j + 1) == Some(&b'>') {
                    self_closing = true;
                }
                j += 1;
            }
            if j >= b.len() {
                break;
            }
            if b[j] == b'>' {
                j += 1;
                break;
            }
            let a0 = j;
            while j < b.len() && !is_ws(b[j]) && b[j] != b'>' && b[j] != b'=' && !(b[j] == b'/' && j > a0) {
                j += 1;
            }
            let j2 = self.boundary(j);
            let aname = &self.s[a0..j2];
            j = j2;
            while j < b.len() && is_ws(b[j]) {
                j += 1;
            }
            let mut value: Cow<'a, str> = Cow::Borrowed("");
            if j < b.len() && b[j] == b'=' {
                j += 1;
                while j < b.len() && is_ws(b[j]) {
                    j += 1;
                }
                if j < b.len() && (b[j] == b'"' || b[j] == b'\'') {
                    let q = b[j];
                    let v0 = j + 1;
                    let v1 = b[v0..].iter().position(|&c| c == q).map_or(b.len(), |p| v0 + p);
                    value = decode_entities(&self.s[v0..v1]);
                    j = (v1 + 1).min(b.len());
                } else {
                    let v0 = j;
                    while j < b.len() && !is_ws(b[j]) && b[j] != b'>' {
                        j += 1;
                    }
                    let j3 = self.boundary(j);
                    value = decode_entities(&self.s[v0..j3]);
                    j = j3;
                }
            }
            if !aname.is_empty() && attrs.len() < 64 {
                attrs.push((aname, value));
            }
        }
        self.pos = self.boundary(j);
        if !self_closing && RAW.iter().any(|r| name.eq_ignore_ascii_case(r)) {
            let mut close = [0u8; 12];
            close[0] = b'<';
            close[1] = b'/';
            close[2..2 + name.len()].copy_from_slice(name.as_bytes());
            for c in &mut close[2..2 + name.len()] {
                *c = c.to_ascii_lowercase();
            }
            let needle = &close[..2 + name.len()];
            let body_start = self.pos;
            let (body_end, next) = match find_ci(b, body_start, needle) {
                Some(e) => {
                    let gt = b[e..].iter().position(|&c| c == b'>').map_or(b.len(), |p| e + p + 1);
                    (e, gt)
                }
                None => (b.len(), b.len()),
            };
            self.pos = next;
            return Some(Tok::Raw { name, body: &self.s[body_start..body_end] });
        }
        Some(Tok::Start { name, attrs, self_closing })
    }
}

// ---------------------------------------------------------------------------------------
// Entities

const ENTITIES: &[(&str, u32)] = &[
    ("nbsp", 0xA0),
    ("amp", 0x26),
    ("lt", 0x3C),
    ("gt", 0x3E),
    ("quot", 0x22),
    ("apos", 0x27),
    ("iexcl", 0xA1),
    ("cent", 0xA2),
    ("pound", 0xA3),
    ("curren", 0xA4),
    ("yen", 0xA5),
    ("brvbar", 0xA6),
    ("sect", 0xA7),
    ("uml", 0xA8),
    ("copy", 0xA9),
    ("ordf", 0xAA),
    ("laquo", 0xAB),
    ("not", 0xAC),
    ("shy", 0xAD),
    ("reg", 0xAE),
    ("macr", 0xAF),
    ("deg", 0xB0),
    ("plusmn", 0xB1),
    ("sup2", 0xB2),
    ("sup3", 0xB3),
    ("acute", 0xB4),
    ("micro", 0xB5),
    ("para", 0xB6),
    ("middot", 0xB7),
    ("cedil", 0xB8),
    ("sup1", 0xB9),
    ("ordm", 0xBA),
    ("raquo", 0xBB),
    ("frac14", 0xBC),
    ("frac12", 0xBD),
    ("frac34", 0xBE),
    ("iquest", 0xBF),
    ("Agrave", 0xC0),
    ("Aacute", 0xC1),
    ("Acirc", 0xC2),
    ("Atilde", 0xC3),
    ("Auml", 0xC4),
    ("Aring", 0xC5),
    ("AElig", 0xC6),
    ("Ccedil", 0xC7),
    ("Egrave", 0xC8),
    ("Eacute", 0xC9),
    ("Ecirc", 0xCA),
    ("Euml", 0xCB),
    ("Igrave", 0xCC),
    ("Iacute", 0xCD),
    ("Icirc", 0xCE),
    ("Iuml", 0xCF),
    ("ETH", 0xD0),
    ("Ntilde", 0xD1),
    ("Ograve", 0xD2),
    ("Oacute", 0xD3),
    ("Ocirc", 0xD4),
    ("Otilde", 0xD5),
    ("Ouml", 0xD6),
    ("times", 0xD7),
    ("Oslash", 0xD8),
    ("Ugrave", 0xD9),
    ("Uacute", 0xDA),
    ("Ucirc", 0xDB),
    ("Uuml", 0xDC),
    ("Yacute", 0xDD),
    ("THORN", 0xDE),
    ("szlig", 0xDF),
    ("agrave", 0xE0),
    ("aacute", 0xE1),
    ("acirc", 0xE2),
    ("atilde", 0xE3),
    ("auml", 0xE4),
    ("aring", 0xE5),
    ("aelig", 0xE6),
    ("ccedil", 0xE7),
    ("egrave", 0xE8),
    ("eacute", 0xE9),
    ("ecirc", 0xEA),
    ("euml", 0xEB),
    ("igrave", 0xEC),
    ("iacute", 0xED),
    ("icirc", 0xEE),
    ("iuml", 0xEF),
    ("eth", 0xF0),
    ("ntilde", 0xF1),
    ("ograve", 0xF2),
    ("oacute", 0xF3),
    ("ocirc", 0xF4),
    ("otilde", 0xF5),
    ("ouml", 0xF6),
    ("divide", 0xF7),
    ("oslash", 0xF8),
    ("ugrave", 0xF9),
    ("uacute", 0xFA),
    ("ucirc", 0xFB),
    ("uuml", 0xFC),
    ("yacute", 0xFD),
    ("thorn", 0xFE),
    ("yuml", 0xFF),
    ("OElig", 0x152),
    ("oelig", 0x153),
    ("Scaron", 0x160),
    ("scaron", 0x161),
    ("Yuml", 0x178),
    ("fnof", 0x192),
    ("circ", 0x2C6),
    ("tilde", 0x2DC),
    ("ensp", 0x2002),
    ("emsp", 0x2003),
    ("thinsp", 0x2009),
    ("zwnj", 0x200C),
    ("zwj", 0x200D),
    ("lrm", 0x200E),
    ("rlm", 0x200F),
    ("ndash", 0x2013),
    ("mdash", 0x2014),
    ("lsquo", 0x2018),
    ("rsquo", 0x2019),
    ("sbquo", 0x201A),
    ("ldquo", 0x201C),
    ("rdquo", 0x201D),
    ("bdquo", 0x201E),
    ("dagger", 0x2020),
    ("Dagger", 0x2021),
    ("bull", 0x2022),
    ("hellip", 0x2026),
    ("permil", 0x2030),
    ("prime", 0x2032),
    ("Prime", 0x2033),
    ("lsaquo", 0x2039),
    ("rsaquo", 0x203A),
    ("oline", 0x203E),
    ("frasl", 0x2044),
    ("euro", 0x20AC),
    ("trade", 0x2122),
    ("larr", 0x2190),
    ("uarr", 0x2191),
    ("rarr", 0x2192),
    ("darr", 0x2193),
    ("harr", 0x2194),
    ("lArr", 0x21D0),
    ("uArr", 0x21D1),
    ("rArr", 0x21D2),
    ("dArr", 0x21D3),
    ("hArr", 0x21D4),
    ("minus", 0x2212),
    ("radic", 0x221A),
    ("infin", 0x221E),
    ("ne", 0x2260),
    ("equiv", 0x2261),
    ("le", 0x2264),
    ("ge", 0x2265),
    ("sum", 0x2211),
    ("prod", 0x220F),
    ("asymp", 0x2248),
    ("loz", 0x25CA),
    ("spades", 0x2660),
    ("clubs", 0x2663),
    ("hearts", 0x2665),
    ("diams", 0x2666),
];

/// Entities a browser also reads without the closing `;`.
const LEGACY: [&str; 8] = ["amp", "lt", "gt", "quot", "nbsp", "copy", "reg", "AMP"];

fn entity(name: &str) -> Option<char> {
    if name == "AMP" {
        return Some('&');
    }
    if name == "LT" {
        return Some('<');
    }
    if name == "GT" {
        return Some('>');
    }
    if name == "QUOT" {
        return Some('"');
    }
    ENTITIES.iter().find(|(n, _)| *n == name).and_then(|(_, c)| char::from_u32(*c))
}

fn numeric_ref(digits: &str, hex: bool) -> char {
    let v = if hex { u32::from_str_radix(digits, 16).ok() } else { digits.parse::<u32>().ok() };
    match v {
        Some(0) | None => '\u{FFFD}',
        Some(v @ 0x80..=0x9F) => text::w1252_char(v as u8),
        Some(v) => char::from_u32(v).unwrap_or('\u{FFFD}'),
    }
}

/// Decodes character references and named entities in HTML text.
pub fn decode_entities(raw: &str) -> Cow<'_, str> {
    if !raw.contains('&') {
        return Cow::Borrowed(raw);
    }
    let b = raw.as_bytes();
    let mut out = String::with_capacity(raw.len());
    let mut i = 0;
    let mut copied = 0;
    while i < b.len() {
        if b[i] != b'&' {
            i += 1;
            continue;
        }
        let rest = &raw[i + 1..];
        let rb = rest.as_bytes();
        // numeric: &#123; &#x7B;
        if rb.first() == Some(&b'#') {
            let hex = matches!(rb.get(1), Some(b'x' | b'X'));
            let d0 = if hex { 2 } else { 1 };
            let n = rb[d0..]
                .iter()
                .take(8)
                .take_while(|c| if hex { c.is_ascii_hexdigit() } else { c.is_ascii_digit() })
                .count();
            if n > 0 {
                let ch = numeric_ref(&rest[d0..d0 + n], hex);
                out.push_str(&raw[copied..i]);
                out.push(ch);
                i += 1 + d0 + n;
                if b.get(i) == Some(&b';') {
                    i += 1;
                }
                copied = i;
                continue;
            }
        } else {
            let n = rb.iter().take(32).take_while(|c| c.is_ascii_alphanumeric()).count();
            let name = &rest[..n];
            if rb.get(n) == Some(&b';') {
                if let Some(ch) = entity(name) {
                    out.push_str(&raw[copied..i]);
                    out.push(ch);
                    i += 2 + n;
                    copied = i;
                    continue;
                }
            } else if let Some(l) = LEGACY.iter().find(|l| name.starts_with(**l)) {
                if let Some(ch) = entity(l) {
                    out.push_str(&raw[copied..i]);
                    out.push(ch);
                    i += 1 + l.len();
                    copied = i;
                    continue;
                }
            }
        }
        i += 1;
    }
    out.push_str(&raw[copied..]);
    Cow::Owned(out)
}

// ---------------------------------------------------------------------------------------
// Styles: mso-number-format in <style> rules and style attributes

/// Undoes CSS escapes (`\#` → `#`, `\0022` → `"`) and removes surrounding quotes.
fn css_unescape(v: &str) -> String {
    let v = v.trim();
    let v = if v.len() >= 2 && ((v.starts_with('"') && v.ends_with('"')) || (v.starts_with('\'') && v.ends_with('\'')))
    {
        &v[1..v.len() - 1]
    } else {
        v
    };
    let mut out = String::with_capacity(v.len());
    let mut it = v.chars().peekable();
    while let Some(c) = it.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        let mut hex = String::new();
        while hex.len() < 6 {
            match it.peek() {
                Some(h) if h.is_ascii_hexdigit() => {
                    hex.push(*h);
                    it.next();
                }
                _ => break,
            }
        }
        if !hex.is_empty() {
            if it.peek() == Some(&' ') {
                it.next();
            }
            out.push(u32::from_str_radix(&hex, 16).ok().and_then(char::from_u32).unwrap_or('\u{FFFD}'));
        } else if let Some(n) = it.next() {
            out.push(n);
        }
    }
    out
}

/// The `mso-number-format` value in a list of CSS declarations.
fn mso_format(decls: &str) -> Option<String> {
    let b = decls.as_bytes();
    let at = find_ci(b, 0, b"mso-number-format")?;
    let mut i = at + "mso-number-format".len();
    while i < b.len() && is_ws(b[i]) {
        i += 1;
    }
    if b.get(i) != Some(&b':') {
        return None;
    }
    i += 1;
    while i < b.len() && is_ws(b[i]) {
        i += 1;
    }
    // the value runs to a ';' outside quotes (a backslash escapes the next character)
    let start = i;
    let mut quote = 0u8;
    while i < b.len() {
        let c = b[i];
        if c == b'\\' {
            i += 2;
            continue;
        }
        if quote != 0 {
            if c == quote {
                quote = 0;
            }
        } else if c == b'"' || c == b'\'' {
            quote = c;
        } else if c == b';' || c == b'}' {
            break;
        }
        i += 1;
    }
    let i = i.min(b.len());
    let mut end = i;
    while end > start && !decls.is_char_boundary(end) {
        end -= 1;
    }
    let v = css_unescape(&decls[start..end]);
    // Excel writes its named formats bare: mso-number-format:Percent
    let named = crate::xml2003::named_format(v.trim());
    if named != v.trim() {
        return Some(String::from(named));
    }
    Some(v)
}

struct Prescan {
    sheet_name: Option<String>,
    classes: BTreeMap<String, (usize, String)>,
    td_format: Option<String>,
}

fn add_css(css: &str, classes: &mut BTreeMap<String, (usize, String)>, td: &mut Option<String>, order: &mut usize) {
    // strip comments
    let mut clean = String::with_capacity(css.len());
    let mut rest = css;
    while let Some(p) = rest.find("/*") {
        clean.push_str(&rest[..p]);
        rest = match rest[p + 2..].find("*/") {
            Some(e) => &rest[p + 2 + e + 2..],
            None => "",
        };
    }
    clean.push_str(rest);
    let mut rest = clean.as_str();
    while let Some(open) = rest.find('{') {
        let selectors = &rest[..open];
        let close = rest[open..].find('}').map_or(rest.len(), |c| open + c);
        let decls = &rest[open + 1..close];
        if let Some(fmt) = mso_format(decls) {
            for sel in selectors.split(',') {
                let sel = sel.trim();
                let last = sel.rsplit(|c: char| c.is_ascii_whitespace() || c == '>').next().unwrap_or("");
                if last.eq_ignore_ascii_case("td") || last.eq_ignore_ascii_case("th") {
                    *td = Some(fmt.clone());
                } else if let Some(dot) = last.rfind('.') {
                    let class = &last[dot + 1..];
                    if !class.is_empty() && classes.len() < 100_000 {
                        *order += 1;
                        classes.insert(String::from(class), (*order, fmt.clone()));
                    }
                }
            }
        }
        rest = if close < rest.len() { &rest[close + 1..] } else { "" };
    }
}

/// `<x:Name>` of the first `<x:ExcelWorksheet>` in an Excel comment block.
fn x_name(comment: &str) -> Option<String> {
    let b = comment.as_bytes();
    let ws = find_ci(b, 0, b"excelworksheet")?;
    let open = find_ci(b, ws, b"<x:name>")?;
    let start = open + "<x:name>".len();
    let end = find_ci(b, start, b"</x:name>")?;
    let name = decode_entities(comment[start..end].trim()).into_owned();
    (!name.is_empty()).then_some(name)
}

fn prescan(text: &str) -> Prescan {
    let mut lx = Lexer::new(text);
    let mut title = None;
    let mut xname = None;
    let mut classes = BTreeMap::new();
    let mut td = None;
    let mut order = 0usize;
    while let Some(t) = lx.next() {
        match t {
            Tok::Raw { name, body } if name.eq_ignore_ascii_case("style") => {
                add_css(body, &mut classes, &mut td, &mut order)
            }
            Tok::Raw { name, body } if name.eq_ignore_ascii_case("title") && title.is_none() => {
                let t = collapse(&decode_entities(body));
                if !t.is_empty() {
                    title = Some(t);
                }
            }
            Tok::Raw { name, body } if name.eq_ignore_ascii_case("xml") && xname.is_none() => xname = x_name(body),
            Tok::Comment(c) if xname.is_none() && c.len() > 10 => xname = x_name(c),
            _ => {}
        }
    }
    Prescan { sheet_name: xname.or(title).map(|n| sheet_tab_name(&n)), classes, td_format: td }
}

/// A sheet name as Excel allows it: at most 31 characters, none of `: \ / ? * [ ]`.
fn sheet_tab_name(n: &str) -> String {
    let s: String = n.chars().filter(|c| !matches!(c, ':' | '\\' | '/' | '?' | '*' | '[' | ']')).take(31).collect();
    if s.trim().is_empty() { String::from("Sheet1") } else { s }
}

fn collapse(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut space = false;
    for c in s.chars() {
        if matches!(c, ' ' | '\t' | '\n' | '\r' | '\x0C') {
            space = !out.is_empty();
        } else {
            if space {
                out.push(' ');
                space = false;
            }
            out.push(c);
        }
    }
    out
}

// ---------------------------------------------------------------------------------------
// Numbers and dates written as text

/// Reads text as a number the way Excel reads what is typed into a cell: a sign or
/// parentheses, a currency sign, thousands commas in groups of three, a decimal point,
/// an exponent, a trailing `%`. Returns the number and its digits.
pub fn parse_number(s: &str) -> Option<(f64, String)> {
    let mut t = s.trim_matches(|c: char| c.is_whitespace());
    let mut neg = false;
    if let Some(inner) = t.strip_prefix('(').and_then(|x| x.strip_suffix(')')) {
        neg = true;
        t = inner.trim();
    }
    if let Some(r) = t.strip_prefix('-') {
        neg = !neg;
        t = r.trim_start();
    } else if let Some(r) = t.strip_prefix('+') {
        t = r.trim_start();
    }
    for cur in ['₩', '￦', '\\', '$', '€', '£', '¥'] {
        if let Some(r) = t.strip_prefix(cur) {
            t = r.trim_start();
            break;
        }
    }
    if !neg {
        if let Some(r) = t.strip_prefix('-') {
            neg = true;
            t = r;
        }
    }
    let mut pct = false;
    if let Some(r) = t.strip_suffix('%') {
        pct = true;
        t = r.trim_end();
    }
    let b = t.as_bytes();
    if b.is_empty() {
        return None;
    }
    // integer part with optional thousands commas
    let mut i = 0;
    let mut digits = String::with_capacity(b.len() + 1);
    if neg {
        digits.push('-');
    }
    let mut group = 0usize;
    let mut saw_comma = false;
    let mut int_digits = 0usize;
    while i < b.len() {
        match b[i] {
            c @ b'0'..=b'9' => {
                digits.push(c as char);
                group += 1;
                int_digits += 1;
            }
            b',' => {
                if int_digits == 0 || (saw_comma && group != 3) || (!saw_comma && group > 3) {
                    return None;
                }
                saw_comma = true;
                group = 0;
            }
            _ => break,
        }
        i += 1;
    }
    if saw_comma && group != 3 {
        return None;
    }
    let mut frac = 0usize;
    if b.get(i) == Some(&b'.') {
        digits.push('.');
        i += 1;
        while i < b.len() && b[i].is_ascii_digit() {
            digits.push(b[i] as char);
            i += 1;
            frac += 1;
        }
    }
    if int_digits + frac == 0 {
        return None;
    }
    if matches!(b.get(i), Some(b'e' | b'E')) {
        let mut j = i + 1;
        let mut e = String::from("E");
        if matches!(b.get(j), Some(b'+' | b'-')) {
            e.push(b[j] as char);
            j += 1;
        }
        let n = b[j..].iter().take_while(|c| c.is_ascii_digit()).count();
        if n == 0 {
            return None;
        }
        e.push_str(&t[j..j + n]);
        digits.push_str(&e);
        i = j + n;
    }
    if i != b.len() {
        return None;
    }
    let mut v: f64 = digits.parse().ok()?;
    if !v.is_finite() {
        return None;
    }
    if pct {
        v /= 100.0;
        return Some((v, crate::number_text(v)));
    }
    Some((v, digits))
}

/// Reads `2024-01-15`, `2024/1/15`, `2024.01.15.` with an optional time (`13:45`,
/// `13:45:30`, `T13:45:30`) as a serial day number.
pub fn parse_date(s: &str, date1904: bool) -> Option<f64> {
    let s = s.trim();
    let b = s.as_bytes();
    let mut i = 0;
    let mut parts = [0i64; 3];
    for (k, p) in parts.iter_mut().enumerate() {
        let n = b[i..].iter().take_while(|c| c.is_ascii_digit()).count();
        let want = if k == 0 { 4 } else { 2 };
        if n == 0 || n > want || (k == 0 && n != 4) {
            return None;
        }
        *p = s[i..i + n].parse().ok()?;
        i += n;
        if k < 2 {
            if !matches!(b.get(i), Some(b'-' | b'/' | b'.')) {
                return None;
            }
            i += 1;
        }
    }
    if b.get(i) == Some(&b'.') {
        i += 1;
    }
    // a day the month does not have is text, as Excel reads it (but 1900-02-29, which
    // Excel's 1900 calendar has)
    let [y, m, d] = parts;
    let leap = (y % 4 == 0 && y % 100 != 0) || y % 400 == 0 || (y == 1900 && !date1904);
    let days = match m {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if leap => 29,
        2 => 28,
        _ => return None,
    };
    if d < 1 || d > days {
        return None;
    }
    // Excel's day 60 is 1900-02-29: the day after 1900-02-28
    let (d, after) = if (y, m, d) == (1900, 2, 29) { (28, 1.0) } else { (d, 0.0) };
    let date = alloc::format!("{y:04}-{m:02}-{d:02}");
    let rest = s[i..].trim_start_matches([' ', 'T']);
    if rest.is_empty() {
        return date::from_iso(&date, date1904).map(|v| v + after);
    }
    let tb = rest.as_bytes();
    if !tb.iter().all(|c| c.is_ascii_digit() || *c == b':' || *c == b'.') || !rest.contains(':') {
        return None;
    }
    date::from_iso(&alloc::format!("{date}T{rest}"), date1904).map(|v| v + after)
}

// ---------------------------------------------------------------------------------------
// Layout

struct OpenCell {
    row: usize,
    col: usize,
    text: String,
    style_fmt: Option<String>,
    class_fmt: Option<String>,
    x_num: Option<String>,
    x_str: Option<String>,
    x_bool: Option<String>,
    x_fmla: Option<String>,
}

struct OpenTable {
    start: usize,
    /// Rows started so far (the current row is `rows - 1`).
    rows: usize,
    /// Rows the table covers, rowspans included.
    extent: usize,
    col: usize,
    /// Per column: the first relative row not covered by a rowspan above.
    occ: Vec<usize>,
    cell: Option<OpenCell>,
    /// Tables nested inside this one's current cell.
    nested: usize,
}

struct Layout<'p> {
    page: &'p Page,
    general: NumFmt,
    b: Builder,
    next_row: usize,
    line: String,
    table: Option<OpenTable>,
    hidden: usize,
}

fn attr<'v>(attrs: &'v [(&str, Cow<'_, str>)], name: &str) -> Option<&'v str> {
    attrs.iter().find(|(n, _)| n.eq_ignore_ascii_case(name)).map(|(_, v)| v.as_ref())
}

fn span(attrs: &[(&str, Cow<'_, str>)], name: &str, max: usize) -> usize {
    match attr(attrs, name).map(|v| v.trim().trim_end_matches(';')) {
        Some(v) => {
            let n = v.bytes().take_while(u8::is_ascii_digit).count();
            match v[..n].parse::<usize>() {
                Ok(0) | Err(_) => 1,
                Ok(k) => k.min(max),
            }
        }
        None => 1,
    }
}

const BLOCKS: [&str; 22] = [
    "p",
    "div",
    "h1",
    "h2",
    "h3",
    "h4",
    "h5",
    "h6",
    "li",
    "ul",
    "ol",
    "dl",
    "dt",
    "dd",
    "pre",
    "blockquote",
    "center",
    "address",
    "hr",
    "form",
    "fieldset",
    "caption",
];

fn is_block(name: &str) -> bool {
    BLOCKS.iter().any(|b| name.eq_ignore_ascii_case(b))
}

/// Text pieces into a cell or a loose line: white space runs become one space, kept
/// until the text is finished.
fn push_text(dst: &mut String, piece: &str) {
    for c in piece.chars() {
        if matches!(c, ' ' | '\t' | '\n' | '\r' | '\x0C') {
            if !dst.is_empty() && !dst.ends_with(' ') && !dst.ends_with('\n') {
                dst.push(' ');
            }
        } else {
            dst.push(c);
        }
    }
}

fn push_break(dst: &mut String) {
    while dst.ends_with(' ') {
        dst.pop();
    }
    dst.push('\n');
}

/// Each line trimmed of white space (and `&nbsp;` at the ends of the whole text), blank
/// lines at the start and end dropped.
fn finish_text(raw: &str) -> String {
    let lines: Vec<&str> = raw.split('\n').map(|l| l.trim_matches(' ')).collect();
    let first = lines.iter().position(|l| !l.is_empty());
    let last = lines.iter().rposition(|l| !l.is_empty());
    let mut out = match (first, last) {
        (Some(a), Some(z)) => lines[a..=z].join("\n"),
        _ => String::new(),
    };
    let trimmed = out.trim_matches(|c: char| c == '\u{A0}' || c == ' ' || c == '\n');
    if trimmed.len() != out.len() {
        out = String::from(trimmed);
    }
    out
}

impl<'p> Layout<'p> {
    fn flush_line(&mut self) -> Result<(), Error> {
        if self.line.is_empty() {
            return Ok(());
        }
        let raw = core::mem::take(&mut self.line);
        for l in finish_text(&raw).split('\n') {
            let l = l.trim_matches(|c: char| c == ' ' || c == '\u{A0}');
            if l.is_empty() {
                continue;
            }
            self.b.check_text(l)?;
            let row = self.next_row;
            self.b.put(row, 0, text_cell(String::from(l), &self.general))?;
            self.next_row += 1;
        }
        Ok(())
    }

    fn text(&mut self, s: &str) -> Result<(), Error> {
        if self.hidden > 0 {
            return Ok(());
        }
        let decoded = decode_entities(s);
        match &mut self.table {
            Some(t) => {
                if let Some(c) = &mut t.cell {
                    push_text(&mut c.text, &decoded);
                    self.b.check_text(&c.text)?;
                }
                // text between cells (not in any cell) is not shown in place; Excel and
                // browsers move it before the table, which this reader leaves out
            }
            None => {
                push_text(&mut self.line, &decoded);
                self.b.check_text(&self.line)?;
            }
        }
        Ok(())
    }

    fn break_line(&mut self) -> Result<(), Error> {
        match &mut self.table {
            Some(t) => {
                if let Some(c) = &mut t.cell {
                    if !c.text.is_empty() {
                        push_break(&mut c.text);
                    }
                }
                Ok(())
            }
            None => self.flush_line(),
        }
    }

    fn start_table(&mut self) -> Result<(), Error> {
        match &mut self.table {
            Some(t) => {
                t.nested += 1;
                if let Some(c) = &mut t.cell {
                    if !c.text.is_empty() && !c.text.ends_with('\n') {
                        push_break(&mut c.text);
                    }
                }
            }
            None => {
                self.flush_line()?;
                self.table = Some(OpenTable {
                    start: self.next_row,
                    rows: 0,
                    extent: 0,
                    col: 0,
                    occ: Vec::new(),
                    cell: None,
                    nested: 0,
                });
            }
        }
        Ok(())
    }

    fn end_table(&mut self) -> Result<(), Error> {
        let Some(t) = &mut self.table else { return Ok(()) };
        if t.nested > 0 {
            t.nested -= 1;
            if let Some(c) = &mut t.cell {
                if !c.text.is_empty() {
                    push_break(&mut c.text);
                }
            }
            return Ok(());
        }
        self.close_cell()?;
        if let Some(t) = self.table.take() {
            self.next_row = t.start + t.extent.max(t.rows);
        }
        Ok(())
    }

    fn start_row(&mut self) -> Result<(), Error> {
        let Some(t) = &mut self.table else { return Ok(()) };
        if t.nested > 0 {
            if let Some(c) = &mut t.cell {
                if !c.text.is_empty() {
                    push_break(&mut c.text);
                }
            }
            return Ok(());
        }
        self.close_cell()?;
        if let Some(t) = &mut self.table {
            t.rows += 1;
            t.extent = t.extent.max(t.rows);
            t.col = 0;
            if t.start + t.rows > crate::MAX_ROWS {
                return Err(Error::Limit("rows"));
            }
        }
        Ok(())
    }

    fn start_cell(&mut self, attrs: &[(&str, Cow<'_, str>)]) -> Result<(), Error> {
        let Some(t) = &mut self.table else { return Ok(()) };
        if t.nested > 0 {
            if let Some(c) = &mut t.cell {
                if !c.text.is_empty() && !c.text.ends_with('\n') && !c.text.ends_with(' ') {
                    c.text.push(' ');
                }
            }
            return Ok(());
        }
        self.close_cell()?;
        let Some(t) = &mut self.table else { return Ok(()) };
        if t.rows == 0 {
            // a cell before any <tr>
            t.rows = 1;
            t.extent = t.extent.max(1);
        }
        let r = t.rows - 1;
        // skip the columns that a rowspan above still covers
        let from = t.col;
        while t.occ.get(t.col).is_some_and(|&until| until > r) {
            t.col += 1;
        }
        let rowspan = span(attrs, "rowspan", 65534);
        let colspan = span(attrs, "colspan", 1000);
        let col = t.col;
        self.b.spend(col - from + colspan - 1)?;
        if col + colspan > crate::MAX_COLS {
            return Err(Error::Limit("columns"));
        }
        if t.occ.len() < col + colspan {
            t.occ.resize(col + colspan, 0);
        }
        for o in &mut t.occ[col..col + colspan] {
            *o = r + rowspan;
        }
        t.extent = t.extent.max(r + rowspan);
        t.col = col + colspan;
        let row = t.start + r;
        if rowspan > 1 || colspan > 1 {
            let last_row = (row + rowspan - 1).min(crate::MAX_ROWS - 1);
            self.b.merge(Range { first_row: row, first_col: col, last_row, last_col: col + colspan - 1 })?;
        }
        let style_fmt = attr(attrs, "style").and_then(mso_format);
        let class_fmt = attr(attrs, "class").and_then(|cls| {
            cls.split_ascii_whitespace()
                .filter_map(|c| self.page.classes.get(c))
                .max_by_key(|(order, _)| *order)
                .map(|(_, f)| f.clone())
        });
        let get = |n: &str| attr(attrs, n).map(String::from);
        let cell = OpenCell {
            row,
            col,
            text: String::new(),
            style_fmt,
            class_fmt,
            x_num: get("x:num"),
            x_str: get("x:str"),
            x_bool: get("x:bool"),
            x_fmla: get("x:fmla"),
        };
        if let Some(t) = &mut self.table {
            t.cell = Some(cell);
        }
        Ok(())
    }

    fn close_cell(&mut self) -> Result<(), Error> {
        let Some(t) = &mut self.table else { return Ok(()) };
        let Some(c) = t.cell.take() else { return Ok(()) };
        let cell = self.make_cell(c.text.as_str(), &c);
        self.b.put(c.row, c.col, cell)
    }

    fn make_cell(&self, raw: &str, c: &OpenCell) -> Cell {
        let text = finish_text(raw);
        let code = c.style_fmt.as_deref().or(c.class_fmt.as_deref()).or(self.page.td_format.as_deref());
        let parsed;
        let fmt = match code {
            Some(code) => {
                parsed = NumFmt::parse(code);
                &parsed
            }
            None => &self.general,
        };
        let formula = c.x_fmla.as_deref().map(|f| String::from(f.trim().strip_prefix('=').unwrap_or(f.trim())));
        let mut cell = if let Some(s) = &c.x_str {
            text_cell(if s.is_empty() { text } else { s.clone() }, fmt)
        } else if let Some(v) = &c.x_num {
            let src = if v.trim().is_empty() { text.as_str() } else { v.as_str() };
            match parse_number(src) {
                Some((n, digits)) => number_cell(n, digits, fmt, false),
                None => text_cell(text, fmt),
            }
        } else if let Some(v) = &c.x_bool {
            let v = if v.trim().is_empty() { text.as_str() } else { v.as_str() };
            match v.trim() {
                t if t.eq_ignore_ascii_case("true") || t == "1" => {
                    Cell { value: Value::Bool(true), display: String::from("TRUE"), formula: None }
                }
                t if t.eq_ignore_ascii_case("false") || t == "0" => {
                    Cell { value: Value::Bool(false), display: String::from("FALSE"), formula: None }
                }
                _ => text_cell(text, fmt),
            }
        } else {
            match code.map(str::trim) {
                None => text_cell(text, &self.general),
                Some("@") => text_cell(text, fmt),
                Some(_) if text.is_empty() => Cell::empty(),
                Some(_) => {
                    let date = if fmt.is_date() { parse_date(&text, false) } else { None };
                    match (date, parse_number(&text)) {
                        (Some(serial), _) => number_cell(serial, crate::number_text(serial), fmt, false),
                        (None, Some((n, digits))) => number_cell(n, digits, fmt, false),
                        (None, None) => text_cell(text, fmt),
                    }
                }
            }
        };
        if let Value::Str(s) = &cell.value {
            if s.is_empty() && formula.is_none() {
                cell = Cell::empty();
            }
        }
        cell.formula = formula;
        cell
    }
}

impl Page {
    pub(crate) fn read(&self, _index: usize, limits: &Limits) -> Result<Table, Error> {
        let mut lay = Layout {
            page: self,
            general: NumFmt::parse("General"),
            b: Builder::new(self.text.len(), limits),
            next_row: 0,
            line: String::new(),
            table: None,
            hidden: 0,
        };
        let mut lx = Lexer::new(&self.text);
        while let Some(tok) = lx.next() {
            match tok {
                Tok::Text(s) => lay.text(s)?,
                Tok::Comment(_) | Tok::Raw { .. } => {}
                Tok::Start { name, attrs, self_closing } => {
                    let n = name;
                    if n.eq_ignore_ascii_case("head") && !self_closing {
                        lay.hidden += 1;
                    } else if n.eq_ignore_ascii_case("body") {
                        lay.hidden = 0;
                    } else if n.eq_ignore_ascii_case("table") {
                        lay.start_table()?;
                    } else if n.eq_ignore_ascii_case("tr") {
                        lay.start_row()?;
                    } else if n.eq_ignore_ascii_case("td") || n.eq_ignore_ascii_case("th") {
                        lay.start_cell(&attrs)?;
                    } else if n.eq_ignore_ascii_case("br") || is_block(n) {
                        lay.break_line()?;
                    }
                }
                Tok::End { name } => {
                    let n = name;
                    if n.eq_ignore_ascii_case("head") {
                        lay.hidden = lay.hidden.saturating_sub(1);
                    } else if n.eq_ignore_ascii_case("table") {
                        lay.end_table()?;
                    } else if n.eq_ignore_ascii_case("td") || n.eq_ignore_ascii_case("th") {
                        if lay.table.as_ref().is_some_and(|t| t.nested == 0) {
                            lay.close_cell()?;
                        }
                    } else if n.eq_ignore_ascii_case("tr") {
                        if lay.table.as_ref().is_some_and(|t| t.nested == 0) {
                            lay.close_cell()?;
                        }
                    } else if n.eq_ignore_ascii_case("br") || is_block(n) {
                        lay.break_line()?;
                    }
                }
            }
        }
        // an unclosed table ends with the page
        while lay.table.is_some() {
            if let Some(t) = &mut lay.table {
                t.nested = 0;
            }
            lay.end_table()?;
        }
        lay.flush_line()?;
        Ok(lay.b.finish())
    }
}
