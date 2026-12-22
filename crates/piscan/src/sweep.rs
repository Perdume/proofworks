//! The text a document holds beside its body: comments, text boxes, charts, page headers,
//! pivot tables, memos. Every format keeps it in parts or records of its own; here it only
//! becomes lines, for the numbers in them.

use std::borrow::Cow;

/// An XML part as text: UTF-8, or UTF-16 with its mark.
pub(crate) fn part(data: &[u8]) -> Cow<'_, str> {
    if data.starts_with(b"\xFF\xFE") || data.starts_with(b"\xFE\xFF") {
        return Cow::Owned(hanenc::detect::decode_auto(data).1.text);
    }
    String::from_utf8_lossy(data)
}

// ---- XML and HTML

struct Tag<'a> {
    /// Without its prefix: `t` of `<a:t>`.
    name: &'a str,
    /// It has a prefix, which the tags of HTML have not.
    prefixed: bool,
    /// What follows the name, up to the `>`.
    rest: &'a str,
    /// `</t>`
    ends: bool,
    /// `<t/>`
    empty: bool,
}

impl Tag<'_> {
    fn attr(&self, key: &str) -> Option<String> {
        let mut rest = self.rest;
        while let Some((name, after)) = rest.split_once('=') {
            let quote = after.trim_start().chars().next().filter(|c| matches!(c, '"' | '\''))?;
            let mut value = after.trim_start()[1..].splitn(2, quote);
            let (value, after) = (value.next()?, value.next()?);
            if name.trim() == key {
                let mut out = String::new();
                unescape_into(value, &mut out);
                return Some(out);
            }
            rest = after;
        }
        None
    }
}

enum Piece<'a> {
    /// Text with entities.
    Text(&'a str),
    /// A CDATA section, as it stands.
    Raw(&'a str),
    Tag(Tag<'a>),
}

/// A document taken apart. Nothing is checked: damaged markup gives the text that is there.
struct Pieces<'a> {
    rest: &'a str,
    /// The quotes in the tags do not come in pairs, so they say nothing.
    unpaired: bool,
}

impl<'a> Pieces<'a> {
    fn of(s: &'a str) -> Pieces<'a> {
        Pieces { rest: s, unpaired: false }
    }
}

impl<'a> Iterator for Pieces<'a> {
    type Item = Piece<'a>;

    fn next(&mut self) -> Option<Piece<'a>> {
        loop {
            let s = self.rest;
            if s.is_empty() {
                return None;
            }
            // a `<` that begins no tag is text
            let starts = |i: &usize| s[i + 1..].starts_with(|c: char| c.is_alphabetic() || "/!?_".contains(c));
            let at = s.match_indices('<').map(|m| m.0).find(starts).unwrap_or(s.len());
            if at > 0 {
                self.rest = &s[at..];
                return Some(Piece::Text(&s[..at]));
            }
            let past = |end: &str| s.find(end).map_or("", |i| &s[i + end.len()..]);
            if let Some(t) = s.strip_prefix("<![CDATA[") {
                self.rest = past("]]>");
                return Some(Piece::Raw(t.split("]]>").next().unwrap_or(t)));
            }
            if s.starts_with("<!--") {
                self.rest = past("-->");
                continue;
            }
            if s.starts_with("<!") || s.starts_with("<?") {
                self.rest = past(">");
                continue;
            }
            // a `>` may stand in the quotes of an attribute
            let mut quote = None;
            let end = s.bytes().take_while(|_| !self.unpaired).position(|b| match (quote, b) {
                (None, b'"' | b'\'') => {
                    quote = Some(b);
                    false
                }
                (Some(q), b) => {
                    if q == b {
                        quote = None;
                    }
                    false
                }
                (None, b) => b == b'>',
            });
            self.unpaired |= end.is_none();
            let end = end.or_else(|| s.find('>')).unwrap_or(s.len());
            self.rest = s.get(end + 1..).unwrap_or("");
            let ends = s.starts_with("</");
            let inner = &s[if ends { 2 } else { 1 }..end];
            let name = inner.split(|c: char| c.is_whitespace() || c == '/').next().unwrap_or("");
            return Some(Piece::Tag(Tag {
                name: name.rsplit(':').next().unwrap_or(name),
                prefixed: name.contains(':'),
                rest: &inner[name.len()..],
                ends,
                empty: inner.ends_with('/'),
            }));
        }
    }
}

/// Elements inside a line: runs, spans, formatting, revisions. Any other begins a new one.
const INLINE: &str = " t r run span a s u b i em strong strike del ins sub sup small big mark font code wbr img \
    fld fldsimple deltext movefrom moveto smarttag hyperlink sdt sdtcontent ";

/// The text of an XML or HTML part, a line for each paragraph, cell or other block, so that a
/// number typed in several runs is whole again.
pub(crate) fn xml(s: &str) -> String {
    let mut out = String::new();
    let line_end = |out: &mut String| {
        if !out.is_empty() && !out.ends_with('\n') {
            out.push('\n');
        }
    };
    // the element whose content is no text, and how deep in others of its name
    let mut skip: Option<(&str, usize)> = None;
    let mut pieces = Pieces::of(s);
    while let Some(p) = pieces.next() {
        if let Some((name, depth)) = &mut skip {
            if let Piece::Tag(t) = &p {
                if t.name == *name && !t.empty {
                    *depth = if t.ends { *depth - 1 } else { *depth + 1 };
                }
            }
            if *depth == 0 {
                skip = None;
            }
            continue;
        }
        let t = match p {
            // the line breaks of the source between two tags
            Piece::Text(t) if t.contains('\n') && t.trim().is_empty() => continue,
            Piece::Text(t) => {
                unescape_into(t, &mut out);
                continue;
            }
            Piece::Raw(t) => {
                out.push_str(t);
                continue;
            }
            Piece::Tag(t) => t,
        };
        // properties (`rPr`, `pPr`) stand between two runs of a line
        if t.name.ends_with("Pr") {
            if !t.ends && !t.empty {
                skip = Some((t.name, 1));
            }
            continue;
        }
        let name = t.name.to_ascii_lowercase();
        match name.as_str() {
            "br" | "cr" | "linebreak" | "line-break" | "tab" | "hyphen" | "nobreakhyphen" | "softhyphen"
            | "nbspace" | "fwspace"
                if t.ends => {}
            "br" | "cr" | "linebreak" | "line-break" => out.push('\n'),
            "tab" => out.push('\t'),
            "hyphen" | "nobreakhyphen" | "softhyphen" => out.push('-'),
            "nbspace" | "fwspace" => out.push(' '),
            "s" if t.empty => out.push(' '),
            // text art of Hangul
            "textart" if !t.ends => out.push_str(&format!("\n{}\n", t.attr("text").unwrap_or_default())),
            // a script is no text, and may hold what looks like a tag
            "script" | "style" if !(t.prefixed || t.ends || t.empty) => {
                let s = pieces.rest;
                let ends = |i: &usize| s[i + 2..].get(..name.len()).is_some_and(|n| n.eq_ignore_ascii_case(&name));
                pieces.rest = s.match_indices("</").map(|m| m.0).find(ends).map_or("", |i| &s[i..]);
            }
            n if t.empty || INLINE.split(' ').any(|i| i == n) => {}
            _ => line_end(&mut out),
        }
    }
    out
}

/// What the pictures of a part show, as their descriptions say: often the name of the file.
pub(crate) fn descriptions(s: &str) -> String {
    let mut out = String::new();
    // most parts have none
    if s.contains("descr=") {
        for p in Pieces::of(s) {
            match p {
                Piece::Tag(t) if !t.ends && matches!(t.name, "cNvPr" | "docPr") => {
                    out.push_str(&t.attr("descr").unwrap_or_default());
                    out.push('\n');
                }
                _ => {}
            }
        }
    }
    out
}

/// Text with its entities (`&amp;`, `&#45;`, `&nbsp;`) resolved.
fn unescape_into(s: &str, out: &mut String) {
    let mut rest = s;
    while let Some(i) = rest.find('&') {
        out.push_str(&rest[..i]);
        let tail = &rest[i..];
        let Some(j) = tail.bytes().take(11).position(|b| b == b';') else {
            out.push('&');
            rest = &tail[1..];
            continue;
        };
        let ent = &tail[1..j];
        let ch = match ent {
            "amp" => Some('&'),
            "lt" => Some('<'),
            "gt" => Some('>'),
            "quot" => Some('"'),
            "apos" => Some('\''),
            "nbsp" | "ensp" | "emsp" | "thinsp" => Some(' '),
            "ndash" | "mdash" | "minus" | "shy" | "hyphen" | "dash" => Some('-'),
            _ => ent
                .strip_prefix("#x")
                .or_else(|| ent.strip_prefix("#X"))
                .and_then(|h| u32::from_str_radix(h, 16).ok())
                .or_else(|| ent.strip_prefix('#').and_then(|d| d.parse().ok()))
                .and_then(char::from_u32),
        };
        match ch {
            Some(c) => {
                out.push(c);
                rest = &tail[j + 1..];
            }
            None => {
                out.push('&');
                rest = &tail[1..];
            }
        }
    }
    out.push_str(rest);
}

/// A page header of Excel without its codes (`&C`, `&"맑은 고딕,굵게"`, `&12`).
pub(crate) fn margins(s: &str) -> String {
    let mut out = String::new();
    let mut rest = s;
    while let Some(i) = rest.find('&') {
        out.push_str(&rest[..i]);
        rest = &rest[i + 1..];
        let mut after = rest.chars();
        match after.next() {
            Some('"') => rest = rest[1..].split_once('"').map_or("", |x| x.1),
            Some('0'..='9') => rest = rest.trim_start_matches(|c: char| c.is_ascii_digit()),
            Some('K') => rest = rest.get(7..).unwrap_or(""),
            Some(c) => {
                match c {
                    '&' => out.push('&'),
                    'L' | 'C' | 'R' => out.push('\n'),
                    _ => {}
                }
                rest = after.as_str();
            }
            None => {}
        }
    }
    out.push_str(rest);
    out
}

/// The copy of its source that a pivot table keeps, as tables: for each field its name and the
/// values listed once, then the records under the names of all.
pub(crate) fn pivot(definition: &str, records: &str) -> Vec<Vec<Vec<String>>> {
    let mut fields: Vec<Vec<Vec<String>>> = Vec::new();
    for p in Pieces::of(definition) {
        let Piece::Tag(t) = p else { continue };
        if t.name == "cacheField" && !t.ends {
            fields.push(vec![vec![t.attr("name").unwrap_or_default()]]);
        } else if let (Some(field), "s" | "n" | "d" | "m" | "b" | "e") = (fields.last_mut(), t.name) {
            if !t.ends {
                field.push(vec![t.attr("v").unwrap_or_default()]);
            }
        }
    }
    let mut rows = vec![fields.iter().map(|f| f[0][0].clone()).collect()];
    let mut row = Vec::new();
    for p in Pieces::of(records) {
        let Piece::Tag(t) = p else { continue };
        match t.name {
            "r" if t.ends => rows.push(std::mem::take(&mut row)),
            // its value is among those listed above
            "x" if !t.ends => row.push(String::new()),
            "s" | "n" | "d" | "m" | "b" | "e" if !t.ends => row.push(t.attr("v").unwrap_or_default()),
            _ => {}
        }
    }
    fields.push(rows);
    fields
}

// ---- records of old Excel and Hangul files

fn u16_at(d: &[u8], at: usize) -> Option<u16> {
    d.get(at..at + 2).map(|b| u16::from_le_bytes([b[0], b[1]]))
}

fn u32_at(d: &[u8], at: usize) -> Option<u32> {
    d.get(at..at + 4).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
}

/// Bytes as UTF-16LE. Bytes that are no text become signs that no number has beside it.
pub(crate) fn wide(d: &[u8]) -> String {
    let units: Vec<u16> = d.chunks_exact(2).map(|b| u16::from_le_bytes([b[0], b[1]])).collect();
    String::from_utf16_lossy(&units).replace(char::is_control, "\n")
}

/// The comments, text boxes and page headers of an Excel 97-2003 workbook (or 5.0/95).
pub(crate) fn xls(stream: &[u8]) -> String {
    let mut units: Vec<u16> = Vec::new();
    let mut out = String::new();
    let mut biff8 = true;
    let record = |at: usize| {
        let len = usize::from(u16_at(stream, at + 2)?);
        Some((u16_at(stream, at)?, stream.get(at + 4..at + 4 + len)?))
    };
    // letters of two bytes, or of one when the first bit of `flags` is not set
    let letters = |flags: u8, d: &[u8], most: usize, units: &mut Vec<u16>| {
        let before = units.len();
        match flags & 1 {
            1 => units.extend(d.chunks_exact(2).take(most).map(|b| u16::from_le_bytes([b[0], b[1]]))),
            _ => units.extend(d.iter().take(most).map(|&b| u16::from(b))),
        }
        units.len() - before
    };
    let mut at = 0;
    while let Some((typ, d)) = record(at) {
        at += 4 + d.len();
        match (typ, d) {
            // the first record of a sheet has the version
            (0x0809, [_, version, ..]) => biff8 = *version >= 6,
            // a page header or footer
            (0x0014 | 0x0015, [n, m, flags, text @ ..]) if biff8 => {
                letters(*flags, text, usize::from(u16::from_le_bytes([*n, *m])), &mut units);
                out.push_str(&margins(&String::from_utf16_lossy(&units)));
            }
            (0x0014 | 0x0015, [_, text @ ..]) => {
                out.push_str(&margins(&hanenc::decode_as(text, hanenc::Encoding::Cp949).text));
            }
            // a comment of Excel 5.0/95
            (0x001C, [_, _, _, _, _, _, text @ ..]) if !biff8 => {
                out.push_str(&hanenc::decode_as(text, hanenc::Encoding::Cp949).text);
            }
            // a text box or a comment (TXO): its letters are in the records that follow
            (0x01B6, _) => {
                let mut left = usize::from(u16_at(d, 10).unwrap_or(0));
                while let (1.., Some((0x003C, [flags, text @ ..]))) = (left, record(at)) {
                    at += 5 + text.len();
                    left -= letters(*flags, text, left, &mut units);
                }
                out.push_str(&String::from_utf16_lossy(&units));
            }
            _ => continue,
        }
        units.clear();
        out.push('\n');
    }
    out
}

/// The paragraphs of a section of a Hangul 5.0 file (unpacked), its memos and hidden comments
/// among them, and the text of text art, equations and form fields.
pub(crate) fn hwp(section: &[u8]) -> String {
    let mut out = String::new();
    let mut at = 0;
    while let Some(head) = u32_at(section, at) {
        at += 4;
        let mut len = (head >> 20) as usize;
        if len == 0xFFF {
            len = u32_at(section, at).unwrap_or(0) as usize;
            at += 4;
        }
        let end = at.saturating_add(len).min(section.len());
        let Some(d) = section.get(at..end) else { break };
        at = end;
        match head & 0x3FF {
            67 => {
                let units: Vec<u16> = d.chunks_exact(2).map(|b| u16::from_le_bytes([b[0], b[1]])).collect();
                let mut text = Vec::with_capacity(units.len());
                let mut i = 0;
                while let Some(&u) = units.get(i) {
                    // signs below 32 are controls: one unit long, or eight
                    i += if matches!(u, 0 | 10 | 13 | 24..) { 1 } else { 8 };
                    match u {
                        9 | 10 | 32.. => text.push(u),
                        24 => text.push(u16::from(b'-')),
                        30 | 31 => text.push(u16::from(b' ')),
                        _ => {}
                    }
                }
                out.push_str(&String::from_utf16_lossy(&text));
            }
            88 | 90 | 91 => out.push_str(&wide(d)),
            _ => continue,
        }
        out.push('\n');
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lines_of_markup() {
        for (x, want) in [
            // runs of a paragraph, properties between them
            (
                r#"<a:p><a:r><a:t>&#xC774;&#47492; &amp;</a:t></a:r><a:r><a:rPr b="1"><a:fill><a:x/></a:fill></a:rPr><a:t> 900101-1234568</a:t></a:r></a:p><a:p><a:r><a:t>&lt;b&gt;</a:t></a:r></a:p>"#,
                "이름 & 900101-1234568\n<b>\n",
            ),
            ("<w:t>900101</w:t><w:noBreakHyphen/><w:t>1</w:t><w:tab/><w:br/>2", "900101-1\t\n2"),
            ("<w:rPr><w:old><w:rPr><w:x/></w:rPr>a</w:old></w:rPr>b", "b"),
            ("<p>가</p>\n  <P>나<BR>다 < 라</P><td>a</td><td>b</td>", "가\n나\n다 < 라\na\nb\n"),
            (r#"<x y="a>b" z='"'>c</x><!-- d > --><![CDATA[<e>]]><?f g?>"#, "c\n<e>"),
            (r#"<script>if (a<b) { c("<p>") }</SCRIPT><style>d</style>e&nbsp;f&shy;"#, "e f-"),
            (r#"<hp:textart x="1" text="가 &amp; 나"/>"#, "\n가 & 나\n"),
            // styles of OpenDocument are no style sheet
            (r#"<style:style a="1"/><style:header><text:p>가</text:p></style:header>"#, "가\n"),
            ("<a href='x", ""),
            ("", ""),
        ] {
            assert_eq!(xml(x), want, "{x}");
        }
    }

    #[test]
    fn broken_markup_is_read_once() {
        for unit in ["<a \">\"", "<a b='", "<script>", "<style>", "<!--", "<![CDATA[", "<aPr>", "<", "&"] {
            let start = std::time::Instant::now();
            xml(&unit.repeat(400_000 / unit.len()));
            assert!(start.elapsed().as_secs() < 5, "{unit}: {:?}", start.elapsed());
        }
    }

    #[test]
    fn pictures_described() {
        let x = r#"<wp:docPr id="1" descr="가 &amp; 나.jpg"/><a:t>다</a:t><p:cNvPr id='2' descr='라'></p:cNvPr>"#;
        assert_eq!(descriptions(x), "가 & 나.jpg\n라\n");
        assert_eq!(descriptions("<wp:docPr id=\"1\"/>"), "");
    }

    #[test]
    fn header_codes() {
        for (s, want) in [
            ("&C900101-1", "\n900101-1"),
            (r#"&L&"맑은 고딕,굵게"&12 가&K01+000나 && 다&P/&N"#, "\n 가나 & 다/"),
            ("&", ""),
            ("&K0", ""),
        ] {
            assert_eq!(margins(s), want, "{s}");
        }
    }
}
