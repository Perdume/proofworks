//! The input: package part names mapped to bytes.

use alloc::borrow::Cow;
use alloc::string::String;
use alloc::vec::Vec;

use crate::Error;
use crate::xml::Dom;

/// Part names mapped to their bytes, as a ZIP reader returns them.
///
/// Names are compared after dropping a leading `/` and turning `\` into `/`;
/// when no name matches exactly, an ASCII case-insensitive match is used (OPC
/// part names are case-insensitive).
#[derive(Clone, Debug, Default)]
pub struct Parts<'a> {
    items: Vec<(String, &'a [u8])>,
}

fn norm(name: &str) -> String {
    let n = name.trim_start_matches('/');
    n.replace('\\', "/")
}

impl<'a> Parts<'a> {
    /// An empty map.
    pub fn new() -> Self {
        Parts { items: Vec::new() }
    }

    /// Adds a part (a later part with the same name replaces it).
    pub fn insert(&mut self, name: &str, bytes: &'a [u8]) {
        let n = norm(name);
        if let Some(slot) = self.items.iter_mut().find(|(k, _)| *k == n) {
            slot.1 = bytes;
        } else {
            self.items.push((n, bytes));
        }
    }

    /// The bytes of a part.
    pub fn get(&self, name: &str) -> Option<&'a [u8]> {
        let n = norm(name);
        if let Some((_, b)) = self.items.iter().find(|(k, _)| *k == n) {
            return Some(b);
        }
        self.items.iter().find(|(k, _)| k.eq_ignore_ascii_case(&n)).map(|(_, b)| *b)
    }

    /// Number of parts.
    pub fn len(&self) -> usize {
        self.items.len()
    }

    /// Whether there are no parts.
    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    /// Parts in insertion order.
    pub fn iter(&self) -> impl Iterator<Item = (&str, &'a [u8])> {
        self.items.iter().map(|(k, b)| (k.as_str(), *b))
    }

    /// Part names in insertion order.
    pub fn names(&self) -> impl Iterator<Item = &str> {
        self.items.iter().map(|(k, _)| k.as_str())
    }
}

impl<'a> FromIterator<(&'a str, &'a [u8])> for Parts<'a> {
    fn from_iter<I: IntoIterator<Item = (&'a str, &'a [u8])>>(it: I) -> Self {
        let mut p = Parts::new();
        for (k, v) in it {
            p.insert(k, v);
        }
        p
    }
}

/// A part's bytes as text: UTF-8 (BOM dropped), or UTF-16 with a BOM.
pub(crate) fn text<'a>(name: &str, b: &'a [u8]) -> Result<Cow<'a, str>, Error> {
    if let Some(rest) = b.strip_prefix(b"\xEF\xBB\xBF") {
        return core::str::from_utf8(rest).map(Cow::Borrowed).map_err(|_| Error::Encoding(name.into()));
    }
    let utf16 = |rest: &[u8], le: bool| -> Result<Cow<'a, str>, Error> {
        if rest.len() % 2 != 0 {
            return Err(Error::Encoding(name.into()));
        }
        let units = rest
            .chunks_exact(2)
            .map(|c| if le { u16::from_le_bytes([c[0], c[1]]) } else { u16::from_be_bytes([c[0], c[1]]) });
        let mut s = String::with_capacity(rest.len());
        for c in char::decode_utf16(units) {
            s.push(c.map_err(|_| Error::Encoding(name.into()))?);
        }
        Ok(Cow::Owned(s))
    };
    if let Some(rest) = b.strip_prefix(b"\xFF\xFE") {
        return utf16(rest, true);
    }
    if let Some(rest) = b.strip_prefix(b"\xFE\xFF") {
        return utf16(rest, false);
    }
    core::str::from_utf8(b).map(Cow::Borrowed).map_err(|_| Error::Encoding(name.into()))
}

/// Parses `src` (the text of part `name`).
pub(crate) fn parse<'s>(name: &str, src: &'s str) -> Result<Dom<'s>, Error> {
    Dom::parse(src).map_err(|err| Error::Xml { part: name.into(), err })
}

/// Resolves a relationship target against the part that holds the relationship.
pub(crate) fn resolve(base_part: &str, target: &str) -> String {
    if let Some(abs) = target.strip_prefix('/') {
        return dot_segments(abs);
    }
    let dir = match base_part.rfind('/') {
        Some(i) => &base_part[..=i],
        None => "",
    };
    let mut s = String::from(dir);
    s.push_str(target);
    dot_segments(&s)
}

fn dot_segments(p: &str) -> String {
    let mut out: Vec<&str> = Vec::new();
    for seg in p.split('/') {
        match seg {
            "" | "." => {}
            ".." => {
                out.pop();
            }
            s => out.push(s),
        }
    }
    out.join("/")
}

/// Percent-decodes a relationship target (`%20` and friends); invalid escapes stay.
pub(crate) fn unpercent(s: &str) -> Cow<'_, str> {
    if !s.contains('%') {
        return Cow::Borrowed(s);
    }
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' && i + 2 < b.len() {
            let h = |c: u8| (c as char).to_digit(16);
            if let (Some(a), Some(c)) = (h(b[i + 1]), h(b[i + 2])) {
                out.push((a * 16 + c) as u8);
                i += 3;
                continue;
            }
        }
        out.push(b[i]);
        i += 1;
    }
    match String::from_utf8(out) {
        Ok(s) => Cow::Owned(s),
        Err(_) => Cow::Borrowed(s),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolves() {
        assert_eq!(resolve("word/document.xml", "header1.xml"), "word/header1.xml");
        assert_eq!(resolve("word/document.xml", "../customXml/item.xml"), "customXml/item.xml");
        assert_eq!(resolve("word/document.xml", "/word/footer.xml"), "word/footer.xml");
        assert_eq!(unpercent("a%20b%2"), "a b%2");
        let mut p = Parts::new();
        p.insert("/Word/Document.xml", b"x");
        assert_eq!(p.get("word/document.xml"), Some(&b"x"[..]));
    }
}
