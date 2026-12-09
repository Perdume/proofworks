//! An Office Open XML package as a map from part names to bytes, with the
//! package-level structure the scanner needs: content types and relationships.
//!
//! Reading the zip container is not this crate's job; whoever has the parts (a zip
//! reader, an unpacked directory, a test) fills a [`Package`].

use crate::xml::{self, ns};
use alloc::borrow::ToOwned;
use alloc::collections::BTreeMap;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

/// Parts by name. Names are stored without a leading `/`, as zip entry names are;
/// lookups ignore ASCII case, as OPC part names do.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Package {
    parts: BTreeMap<String, Vec<u8>>,
}

/// One relationship, its target resolved to a part name when it is internal.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Rel {
    pub id: String,
    /// The full relationship type URI.
    pub typ: String,
    /// Target as written.
    pub raw_target: String,
    /// Part name for internal targets (no leading `/`), the raw target otherwise.
    pub target: String,
    pub external: bool,
}

impl Rel {
    /// Last segment of the type URI (`worksheet`, `comments`, `officeDocument`, ...),
    /// the same for transitional, strict and Microsoft extension types.
    pub fn kind(&self) -> &str {
        self.typ.rsplit('/').next().unwrap_or("")
    }
}

/// Normalise a part name: no leading `/`, `\` as `/`.
pub fn normalize(name: &str) -> String {
    let n = name.replace('\\', "/");
    n.trim_start_matches('/').to_string()
}

/// The relationships part that belongs to `source` (`""` for the package itself).
pub fn rels_name(source: &str) -> String {
    let source = normalize(source);
    match source.rfind('/') {
        Some(i) => alloc::format!("{}/_rels/{}.rels", &source[..i], &source[i + 1..]),
        None if source.is_empty() => "_rels/.rels".to_string(),
        None => alloc::format!("_rels/{source}.rels"),
    }
}

/// Resolve a relative target against the directory of `source`.
pub fn resolve(source: &str, target: &str) -> String {
    let target = percent_decode(target.split('#').next().unwrap_or(""));
    let target = target.replace('\\', "/");
    let source = normalize(source);
    let mut segs: Vec<&str> = Vec::new();
    if !target.starts_with('/') {
        if let Some(i) = source.rfind('/') {
            segs.extend(source[..i].split('/'));
        }
    }
    for seg in target.split('/') {
        match seg {
            "" | "." => {}
            ".." => {
                segs.pop();
            }
            s => segs.push(s),
        }
    }
    segs.join("/")
}

fn percent_decode(s: &str) -> String {
    if !s.contains('%') {
        return s.to_owned();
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
    String::from_utf8(out).unwrap_or_else(|_| s.to_owned())
}

impl Package {
    pub fn new() -> Self {
        Package { parts: BTreeMap::new() }
    }

    /// Add or replace a part. Directory entries (names ending in `/`) are ignored.
    pub fn insert(&mut self, name: &str, data: Vec<u8>) {
        let n = normalize(name);
        if n.is_empty() || n.ends_with('/') {
            return;
        }
        if let Some(existing) = self.actual_name(&n) {
            self.parts.insert(existing, data);
        } else {
            self.parts.insert(n, data);
        }
    }

    fn actual_name(&self, name: &str) -> Option<String> {
        let n = normalize(name);
        if self.parts.contains_key(&n) {
            return Some(n);
        }
        self.parts.keys().find(|k| k.eq_ignore_ascii_case(&n)).cloned()
    }

    pub fn get(&self, name: &str) -> Option<&[u8]> {
        let n = normalize(name);
        if let Some(v) = self.parts.get(&n) {
            return Some(v);
        }
        self.parts.iter().find(|(k, _)| k.eq_ignore_ascii_case(&n)).map(|(_, v)| v.as_slice())
    }

    pub fn contains(&self, name: &str) -> bool {
        self.get(name).is_some()
    }

    pub fn remove(&mut self, name: &str) -> Option<Vec<u8>> {
        let n = self.actual_name(name)?;
        self.parts.remove(&n)
    }

    /// Part names in byte order.
    pub fn names(&self) -> impl Iterator<Item = &str> {
        self.parts.keys().map(String::as_str)
    }

    pub fn iter(&self) -> impl Iterator<Item = (&str, &[u8])> {
        self.parts.iter().map(|(k, v)| (k.as_str(), v.as_slice()))
    }

    pub fn len(&self) -> usize {
        self.parts.len()
    }

    pub fn is_empty(&self) -> bool {
        self.parts.is_empty()
    }

    /// Total size of all parts.
    pub fn total_size(&self) -> usize {
        self.parts.values().map(Vec::len).sum()
    }

    /// Relationships of `source` (`""` for the package). Missing or unreadable
    /// relationship parts give no relationships.
    pub fn rels(&self, source: &str) -> Vec<Rel> {
        let name = rels_name(source);
        let Some(bytes) = self.get(&name) else { return Vec::new() };
        let Ok((text, _)) = xml::decode_part(bytes) else { return Vec::new() };
        let Ok(root) = xml::parse(&text) else { return Vec::new() };
        let mut out = Vec::new();
        for r in root.elements().filter(|e| e.local == "Relationship") {
            let (Some(id), Some(typ), Some(raw)) = (r.attr("Id"), r.attr("Type"), r.attr("Target")) else { continue };
            let external = r.attr("TargetMode").is_some_and(|m| m.eq_ignore_ascii_case("External"));
            let target = if external { raw.to_string() } else { resolve(source, raw) };
            out.push(Rel { id: id.into(), typ: typ.into(), raw_target: raw.into(), target, external });
        }
        out
    }

    /// The first internal relationship of `source` whose type ends in `/kind`.
    pub fn rel_of_kind(&self, source: &str, kind: &str) -> Option<Rel> {
        self.rels(source).into_iter().find(|r| !r.external && r.kind() == kind)
    }

    /// The relationship of `source` with id `id`.
    pub fn rel_by_id(&self, source: &str, id: &str) -> Option<Rel> {
        self.rels(source).into_iter().find(|r| r.id == id)
    }

    /// Content type of a part from `[Content_Types].xml` (override, then default by
    /// extension), lower-cased.
    pub fn content_type(&self, name: &str) -> Option<String> {
        let bytes = self.get("[Content_Types].xml")?;
        let (text, _) = xml::decode_part(bytes).ok()?;
        let root = xml::parse(&text).ok()?;
        let n = normalize(name);
        for o in root.elements().filter(|e| e.local == "Override") {
            if let (Some(p), Some(ct)) = (o.attr("PartName"), o.attr("ContentType")) {
                if normalize(&percent_decode(p)).eq_ignore_ascii_case(&n) {
                    return Some(ct.to_ascii_lowercase());
                }
            }
        }
        let ext = n.rsplit_once('.').map(|(_, e)| e)?;
        for d in root.elements().filter(|e| e.local == "Default") {
            if let (Some(x), Some(ct)) = (d.attr("Extension"), d.attr("ContentType")) {
                if x.eq_ignore_ascii_case(ext) {
                    return Some(ct.to_ascii_lowercase());
                }
            }
        }
        None
    }

    /// Text of an XML part (UTF-8 or UTF-16), or why it cannot be read.
    pub fn xml_text(&self, name: &str) -> Option<Result<String, xml::Error>> {
        let bytes = self.get(name)?;
        Some(xml::decode_part(bytes).map(|(t, _)| t.into_owned()))
    }

    /// The main document part named by the package relationships, if any.
    pub fn main_part(&self) -> Option<String> {
        self.rel_of_kind("", "officeDocument").map(|r| r.target).filter(|t| self.contains(t))
    }

    /// Every part reachable from the package relationships through internal
    /// relationships (relationship parts themselves and `[Content_Types].xml` excluded).
    pub fn reachable(&self) -> alloc::collections::BTreeSet<String> {
        let mut seen = alloc::collections::BTreeSet::new();
        let mut todo: Vec<String> = Vec::new();
        for r in self.rels("") {
            if !r.external {
                todo.push(r.target);
            }
        }
        while let Some(p) = todo.pop() {
            let Some(actual) = self.actual_name(&p) else { continue };
            if !seen.insert(actual.clone()) {
                continue;
            }
            for r in self.rels(&actual) {
                if !r.external {
                    todo.push(r.target);
                }
            }
        }
        seen
    }
}

/// True for the namespace URIs of relationships (`r:id` attributes).
pub fn is_rel_ns(uri: &str) -> bool {
    uri == ns::R || uri == ns::R_STRICT
}
