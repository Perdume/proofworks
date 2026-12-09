//! Package plumbing: relationship parts, `[Content_Types].xml`, the HWPX
//! manifest, and part names.

use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use crate::xml::{self, Kind, Token};

/// One relationship of a `.rels` part.
#[derive(Clone, Debug)]
pub struct Rel {
    pub id: String,
    pub typ: String,
    pub target: String,
    pub external: bool,
    /// Byte span of the element in the `.rels` part.
    pub span: (u32, u32),
}

/// Reads the relationships of a `.rels` part (empty when it does not parse).
pub fn read_rels(src: &[u8]) -> Vec<Rel> {
    let Ok(toks) = xml::tokenize(src) else { return Vec::new() };
    let ends = xml::match_ends(&toks);
    let mut out = Vec::new();
    for (i, t) in toks.iter().enumerate() {
        if t.is_open() && xml::local_name(t.name(src)) == b"Relationship" {
            let end = toks[ends[i] as usize].end;
            out.push(Rel {
                id: xml::attr_str(src, t, b"Id").unwrap_or_default(),
                typ: xml::attr_str(src, t, b"Type").unwrap_or_default(),
                target: xml::attr_str(src, t, b"Target").unwrap_or_default(),
                external: xml::attr_str(src, t, b"TargetMode").is_some_and(|m| m == "External"),
                span: (t.start, end),
            });
        }
    }
    out
}

/// `word/document.xml` → `word/_rels/document.xml.rels`.
pub fn rels_name(part: &str) -> String {
    match part.rfind('/') {
        Some(p) => format!("{}/_rels/{}.rels", &part[..p], &part[p + 1..]),
        None => format!("_rels/{part}.rels"),
    }
}

/// Resolves a relationship target against the part that owns it.
pub fn resolve(part: &str, target: &str) -> String {
    let target = target.replace('\\', "/");
    if let Some(abs) = target.strip_prefix('/') {
        return normalize(abs);
    }
    let base = match part.rfind('/') {
        Some(p) => &part[..p + 1],
        None => "",
    };
    normalize(&format!("{base}{target}"))
}

fn normalize(path: &str) -> String {
    let mut segs: Vec<&str> = Vec::new();
    for s in path.split('/') {
        match s {
            "" | "." => {}
            ".." => {
                segs.pop();
            }
            s => segs.push(s),
        }
    }
    segs.join("/")
}

/// The target of `to` written relative to the directory of `from`.
pub fn relative(from: &str, to: &str) -> String {
    let fdir: Vec<&str> = match from.rfind('/') {
        Some(p) => from[..p].split('/').collect(),
        None => Vec::new(),
    };
    let t: Vec<&str> = to.split('/').collect();
    let mut k = 0;
    while k < fdir.len() && k + 1 < t.len() && fdir[k] == t[k] {
        k += 1;
    }
    let mut out = String::new();
    for _ in k..fdir.len() {
        out.push_str("../");
    }
    out.push_str(&t[k..].join("/"));
    out
}

/// Inserts `items` (already serialized) before the root end tag.
pub fn insert_before_root_end(src: &[u8], items: &[u8]) -> Vec<u8> {
    if items.is_empty() {
        return src.to_vec();
    }
    let Ok(toks) = xml::tokenize(src) else { return src.to_vec() };
    let Some(root_end) = toks.iter().rposition(|t| t.kind == Kind::End) else {
        // root is an empty element <Relationships/>: open it
        if let Some(i) = toks.iter().position(|t| t.kind == Kind::Empty) {
            let t = toks[i];
            let mut out = Vec::with_capacity(src.len() + items.len() + 32);
            out.extend_from_slice(&src[..t.end as usize - 2]);
            out.push(b'>');
            out.extend_from_slice(items);
            out.extend_from_slice(b"</");
            out.extend_from_slice(t.name(src));
            out.push(b'>');
            out.extend_from_slice(&src[t.end as usize..]);
            return out;
        }
        return src.to_vec();
    };
    let at = toks[root_end].start as usize;
    let mut out = Vec::with_capacity(src.len() + items.len());
    out.extend_from_slice(&src[..at]);
    out.extend_from_slice(items);
    out.extend_from_slice(&src[at..]);
    out
}

/// Removes byte spans (sorted or not) from `src`.
pub fn remove_spans(src: &[u8], spans: &mut [(u32, u32)]) -> Vec<u8> {
    spans.sort_unstable();
    let mut out = Vec::with_capacity(src.len());
    let mut at = 0usize;
    for &(a, b) in spans.iter() {
        let (a, b) = (a as usize, b as usize);
        if a < at {
            continue;
        }
        out.extend_from_slice(&src[at..a]);
        at = b;
    }
    out.extend_from_slice(&src[at..]);
    out
}

/// A `<Relationship .../>` element.
pub fn rel_xml(id: &str, typ: &str, target: &str) -> Vec<u8> {
    let mut o = Vec::new();
    o.extend_from_slice(b"<Relationship Id=\"");
    xml::escape_attr_into(&mut o, id);
    o.extend_from_slice(b"\" Type=\"");
    xml::escape_attr_into(&mut o, typ);
    o.extend_from_slice(b"\" Target=\"");
    xml::escape_attr_into(&mut o, target);
    o.extend_from_slice(b"\"/>");
    o
}

/// An empty relationships part.
pub const EMPTY_RELS: &[u8] = b"<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\"></Relationships>";

/// Relationship type of an image.
pub const REL_IMAGE: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships/image";

/// Content types: `Default` extensions and `Override` part names.
#[derive(Clone, Debug, Default)]
pub struct Types {
    pub defaults: Vec<(String, String, (u32, u32))>,
    pub overrides: Vec<(String, String, (u32, u32))>,
}

/// Reads `[Content_Types].xml`.
pub fn read_types(src: &[u8]) -> Types {
    let mut ty = Types::default();
    let Ok(toks) = xml::tokenize(src) else { return ty };
    let ends = xml::match_ends(&toks);
    for (i, t) in toks.iter().enumerate() {
        if !t.is_open() {
            continue;
        }
        let span = (t.start, toks[ends[i] as usize].end);
        match xml::local_name(t.name(src)) {
            b"Default" => ty.defaults.push((
                xml::attr_str(src, t, b"Extension").unwrap_or_default().to_ascii_lowercase(),
                xml::attr_str(src, t, b"ContentType").unwrap_or_default(),
                span,
            )),
            b"Override" => ty.overrides.push((
                xml::attr_str(src, t, b"PartName").unwrap_or_default(),
                xml::attr_str(src, t, b"ContentType").unwrap_or_default(),
                span,
            )),
            _ => {}
        }
    }
    ty
}

impl Types {
    /// The content type of a part.
    pub fn of(&self, part: &str) -> Option<&str> {
        let pn = format!("/{part}");
        if let Some((_, c, _)) = self.overrides.iter().find(|(p, _, _)| p.eq_ignore_ascii_case(&pn)) {
            return Some(c);
        }
        let ext = part.rsplit('.').next()?.to_ascii_lowercase();
        self.defaults.iter().find(|(e, _, _)| *e == ext).map(|(_, c, _)| c.as_str())
    }

    /// Whether a `Default` exists for an extension.
    pub fn has_default(&self, ext: &str) -> bool {
        self.defaults.iter().any(|(e, _, _)| e.eq_ignore_ascii_case(ext))
    }
}

/// A `<Default .../>` element.
pub fn default_xml(ext: &str, ctype: &str) -> Vec<u8> {
    let mut o = Vec::new();
    o.extend_from_slice(b"<Default Extension=\"");
    xml::escape_attr_into(&mut o, ext);
    o.extend_from_slice(b"\" ContentType=\"");
    xml::escape_attr_into(&mut o, ctype);
    o.extend_from_slice(b"\"/>");
    o
}

/// An `<Override .../>` element.
pub fn override_xml(part: &str, ctype: &str) -> Vec<u8> {
    let mut o = Vec::new();
    o.extend_from_slice(b"<Override PartName=\"/");
    xml::escape_attr_into(&mut o, part);
    o.extend_from_slice(b"\" ContentType=\"");
    xml::escape_attr_into(&mut o, ctype);
    o.extend_from_slice(b"\"/>");
    o
}

/// Elements of an XML part whose attribute `attr` (any prefix) equals `value`:
/// their spans, for removal from manifests.
pub fn spans_with_attr(src: &[u8], attr: &[u8], value: &str) -> Vec<(u32, u32)> {
    let Ok(toks) = xml::tokenize(src) else { return Vec::new() };
    let ends = xml::match_ends(&toks);
    let mut out = Vec::new();
    for (i, t) in toks.iter().enumerate() {
        if t.is_open() && xml::attr_local_str(src, t, attr).is_some_and(|v| v == value) {
            out.push((t.start, toks[ends[i] as usize].end));
        }
    }
    out
}

/// HWPX manifest item (`opf:item`) of `Contents/content.hpf`.
#[derive(Clone, Debug)]
pub struct Item {
    pub id: String,
    pub href: String,
    pub span: (u32, u32),
}

/// Reads the manifest items and the prefix used for them (`opf`).
pub fn read_items(src: &[u8]) -> (Vec<Item>, String) {
    let mut out = Vec::new();
    let mut pfx = String::from("opf");
    let Ok(toks) = xml::tokenize(src) else { return (out, pfx) };
    let ends = xml::match_ends(&toks);
    for (i, t) in toks.iter().enumerate() {
        if t.is_open() && xml::local_name(t.name(src)) == b"item" {
            pfx = String::from_utf8_lossy(xml::prefix(t.name(src))).to_string();
            out.push(Item {
                id: xml::attr_str(src, t, b"id").unwrap_or_default(),
                href: xml::attr_str(src, t, b"href").unwrap_or_default(),
                span: (t.start, toks[ends[i] as usize].end),
            });
        }
    }
    (out, pfx)
}

/// Inserts `items` before the end tag of the first element named `local`
/// (any prefix): new manifest items go before `</opf:manifest>`.
pub fn insert_into(src: &[u8], local: &[u8], items: &[u8]) -> Vec<u8> {
    if items.is_empty() {
        return src.to_vec();
    }
    let Ok(toks) = xml::tokenize(src) else { return src.to_vec() };
    let ends = xml::match_ends(&toks);
    for (i, t) in toks.iter().enumerate() {
        if t.is_open() && xml::local_name(t.name(src)) == local {
            let mut out = Vec::with_capacity(src.len() + items.len() + 32);
            if t.kind == Kind::Empty {
                out.extend_from_slice(&src[..t.end as usize - 2]);
                out.push(b'>');
                out.extend_from_slice(items);
                out.extend_from_slice(b"</");
                out.extend_from_slice(t.name(src));
                out.push(b'>');
                out.extend_from_slice(&src[t.end as usize..]);
            } else {
                let at = toks[ends[i] as usize].start as usize;
                out.extend_from_slice(&src[..at]);
                out.extend_from_slice(items);
                out.extend_from_slice(&src[at..]);
            }
            return out;
        }
    }
    src.to_vec()
}

/// Rewrites the value of attribute `name` in the start tag `t`.
pub fn set_attr(src: &[u8], t: &Token, name: &[u8], value: &str, out: &mut Vec<u8>) {
    match xml::attr(src, t, name) {
        Some((a, b)) => {
            out.extend_from_slice(&src[t.start as usize..a as usize]);
            xml::escape_attr_into(out, value);
            out.extend_from_slice(&src[b as usize..t.end as usize]);
        }
        None => {
            let close = if t.kind == Kind::Empty { t.end as usize - 2 } else { t.end as usize - 1 };
            out.extend_from_slice(&src[t.start as usize..close]);
            out.push(b' ');
            out.extend_from_slice(name);
            out.extend_from_slice(b"=\"");
            xml::escape_attr_into(out, value);
            out.push(b'"');
            out.extend_from_slice(&src[close..t.end as usize]);
        }
    }
}
