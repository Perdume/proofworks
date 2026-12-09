//! A small pull parser for the XML inside office documents: elements, attributes, text,
//! the five named entities and character references, CDATA; comments, processing
//! instructions and the DOCTYPE are skipped. Names keep their prefix (`w:p`); [`local`]
//! drops it. Malformed input never panics: the parser stops with an error at the first
//! thing it cannot read, and depth and size are capped.

use std::borrow::Cow;

/// Deepest element nesting accepted (real documents stay far below this).
pub const MAX_DEPTH: usize = 512;

#[derive(Debug)]
pub enum Event<'a> {
    Start { name: &'a str, attrs: Vec<(&'a str, Cow<'a, str>)>, empty: bool },
    End { name: &'a str },
    Text(Cow<'a, str>),
}

pub struct Reader<'a> {
    s: &'a str,
    pos: usize,
    depth: usize,
    pending_end: Option<&'a str>,
    pub error: Option<&'static str>,
}

/// The name without its namespace prefix: `w:p` → `p`.
pub fn local(name: &str) -> &str {
    match name.rfind(':') {
        Some(i) => &name[i + 1..],
        None => name,
    }
}

pub fn attr<'b>(attrs: &'b [(&str, Cow<'_, str>)], key: &str) -> Option<&'b str> {
    attrs.iter().find(|(k, _)| *k == key || local(k) == key).map(|(_, v)| v.as_ref())
}

fn is_name_char(c: u8) -> bool {
    !matches!(c, b' ' | b'\t' | b'\r' | b'\n' | b'/' | b'>' | b'=' | b'<' | b'"' | b'\'')
}

/// Decodes `&amp;` `&lt;` `&gt;` `&quot;` `&apos;` `&#N;` `&#xN;`; anything else is kept as
/// written.
pub fn unescape(s: &str) -> Cow<'_, str> {
    if !s.contains('&') {
        return Cow::Borrowed(s);
    }
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(i) = rest.find('&') {
        out.push_str(&rest[..i]);
        rest = &rest[i..];
        let end = rest.as_bytes()[..rest.len().min(12)].iter().position(|&c| c == b';');
        let decoded = end.and_then(|e| {
            let ent = &rest[1..e];
            let c = match ent {
                "amp" => Some('&'),
                "lt" => Some('<'),
                "gt" => Some('>'),
                "quot" => Some('"'),
                "apos" => Some('\''),
                _ if ent.starts_with("#x") || ent.starts_with("#X") => {
                    u32::from_str_radix(&ent[2..], 16).ok().and_then(char::from_u32)
                }
                _ if ent.starts_with('#') => ent[1..].parse::<u32>().ok().and_then(char::from_u32),
                _ => None,
            };
            c.map(|c| (c, e + 1))
        });
        match decoded {
            Some((c, n)) => {
                out.push(c);
                rest = &rest[n..];
            }
            None => {
                out.push('&');
                rest = &rest[1..];
            }
        }
    }
    out.push_str(rest);
    Cow::Owned(out)
}

impl<'a> Reader<'a> {
    pub fn new(s: &'a str) -> Reader<'a> {
        Reader { s, pos: 0, depth: 0, pending_end: None, error: None }
    }

    fn fail(&mut self, why: &'static str) -> Option<Event<'a>> {
        self.error.get_or_insert(why);
        self.pos = self.s.len();
        None
    }

    pub fn next_event(&mut self) -> Option<Event<'a>> {
        if let Some(name) = self.pending_end.take() {
            return Some(Event::End { name });
        }
        loop {
            let s = self.s;
            let b = s.as_bytes();
            if self.pos >= b.len() {
                return None;
            }
            if b[self.pos] != b'<' {
                let end = s[self.pos..].find('<').map_or(s.len(), |i| self.pos + i);
                let text = &s[self.pos..end];
                self.pos = end;
                return Some(Event::Text(unescape(text)));
            }
            let rest = &s[self.pos..];
            if rest.starts_with("<!--") {
                match rest.find("-->") {
                    Some(i) => self.pos += i + 3,
                    None => return self.fail("unterminated comment"),
                }
                continue;
            }
            if rest.starts_with("<![CDATA[") {
                match rest.find("]]>") {
                    Some(i) => {
                        let text = &rest[9..i];
                        self.pos += i + 3;
                        return Some(Event::Text(Cow::Borrowed(text)));
                    }
                    None => return self.fail("unterminated CDATA"),
                }
            }
            if rest.starts_with("<?") {
                match rest.find("?>") {
                    Some(i) => self.pos += i + 2,
                    None => return self.fail("unterminated processing instruction"),
                }
                continue;
            }
            if rest.starts_with("<!") {
                // DOCTYPE (an internal subset in brackets is skipped whole; entities it
                // declares are not expanded).
                let mut depth = 0i32;
                let mut end = None;
                for (i, c) in rest.bytes().enumerate().skip(2) {
                    match c {
                        b'[' => depth += 1,
                        b']' => depth -= 1,
                        b'>' if depth <= 0 => {
                            end = Some(i);
                            break;
                        }
                        _ => {}
                    }
                }
                match end {
                    Some(i) => self.pos += i + 1,
                    None => return self.fail("unterminated declaration"),
                }
                continue;
            }
            if rest.starts_with("</") {
                let Some(i) = rest.find('>') else { return self.fail("unterminated end tag") };
                let name = rest[2..i].trim_end();
                self.pos += i + 1;
                self.depth = self.depth.saturating_sub(1);
                return Some(Event::End { name });
            }
            // start tag
            let start = self.pos + 1;
            let mut p = start;
            while p < b.len() && is_name_char(b[p]) {
                p += 1;
            }
            if p == start {
                return self.fail("bad tag");
            }
            let name = &s[start..p];
            let mut attrs = Vec::new();
            loop {
                while p < b.len() && b[p].is_ascii_whitespace() {
                    p += 1;
                }
                if p >= b.len() {
                    return self.fail("unterminated start tag");
                }
                if b[p] == b'>' {
                    p += 1;
                    self.pos = p;
                    self.depth += 1;
                    if self.depth > MAX_DEPTH {
                        return self.fail("nested too deeply");
                    }
                    return Some(Event::Start { name, attrs, empty: false });
                }
                if b[p] == b'/' {
                    if b.get(p + 1) != Some(&b'>') {
                        return self.fail("bad empty tag");
                    }
                    self.pos = p + 2;
                    self.pending_end = Some(name);
                    return Some(Event::Start { name, attrs, empty: true });
                }
                let ks = p;
                while p < b.len() && is_name_char(b[p]) {
                    p += 1;
                }
                if p == ks {
                    return self.fail("bad attribute");
                }
                let key = &s[ks..p];
                while p < b.len() && b[p].is_ascii_whitespace() {
                    p += 1;
                }
                if b.get(p) != Some(&b'=') {
                    return self.fail("attribute without value");
                }
                p += 1;
                while p < b.len() && b[p].is_ascii_whitespace() {
                    p += 1;
                }
                let q = match b.get(p) {
                    Some(&q @ (b'"' | b'\'')) => q,
                    _ => return self.fail("unquoted attribute"),
                };
                let vs = p + 1;
                let Some(len) = b[vs..].iter().position(|&c| c == q) else {
                    return self.fail("unterminated attribute");
                };
                attrs.push((key, unescape(&s[vs..vs + len])));
                p = vs + len + 1;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn events() {
        let x = "<?xml version=\"1.0\"?><!DOCTYPE a [<!ENTITY e \"x\">]><w:p a='1 &amp; 2'><!-- c --><w:t>A&lt;B&#xAC00;&#44032;</w:t><br/><![CDATA[<raw>]]></w:p>";
        let mut r = Reader::new(x);
        let mut out = Vec::new();
        while let Some(e) = r.next_event() {
            out.push(format!("{e:?}"));
        }
        assert!(r.error.is_none());
        assert_eq!(out.len(), 8, "{out:?}");
        assert!(out[0].contains("\"1 & 2\""));
        assert!(out[2].contains("A<B가가"));
        assert!(out[5].contains("End"));
        assert!(out[6].contains("<raw>"));
    }

    #[test]
    fn malformed_stops() {
        for x in ["<a", "<a b>", "<a b=c>", "<!-- x", "<![CDATA[x", "<a/x>", "</", "<>"] {
            let mut r = Reader::new(x);
            while r.next_event().is_some() {}
            assert!(r.error.is_some(), "{x}");
        }
        let deep = "<a>".repeat(MAX_DEPTH + 5);
        let mut r = Reader::new(&deep);
        while r.next_event().is_some() {}
        assert!(r.error.is_some());
    }
}
