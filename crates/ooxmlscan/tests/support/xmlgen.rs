//! Deterministic generator of XML documents for the expat differential: OOXML-shaped
//! trees with namespaces, references, CDATA, comments and PIs, a third of them
//! corrupted by one small edit (outside the XML declaration). Shared by
//! tests/expat.rs and examples/xmlcorpus.rs.
#![allow(dead_code)]

pub struct Gen(u64);

impl Gen {
    pub fn new(seed: u64) -> Self {
        Gen(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1)
    }
    fn next(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.0 = x;
        x.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }
    fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }
    fn pick<'a>(&mut self, v: &[&'a str]) -> &'a str {
        v[self.below(v.len())]
    }
}

const NAMES: &[&str] = &["a", "b", "x:a", "x:b", "y:c", "sheet", "c", "v", "t", "가나", "_d.e-f"];
const ATTRS: &[&str] = &["r", "s", "t", "x:id", "y:id", "xml:space", "state", "name", "가"];
const URIS: &[&str] = &["u1", "u2", "http://schemas.openxmlformats.org/spreadsheetml/2006/main", "urn:x"];
const TEXT: &[&str] = &[
    "홍길동",
    "010-1234-5678",
    " ",
    "\n",
    "\r\n",
    "\r",
    "\t",
    "&amp;",
    "&lt;",
    "&gt;",
    "&quot;",
    "&apos;",
    "&#10;",
    "&#13;",
    "&#xD55C;",
    "&#65;",
    "a",
    "1",
    "]",
    "]]",
    ">",
    "'",
    "\"",
    "_x000D_",
    "&#x1F600;",
];
const CORRUPT: &[&str] = &[
    "<",
    ">",
    "&",
    ";",
    "/",
    "\"",
    "'",
    "=",
    ":",
    "!",
    "-",
    "?",
    "]",
    "&#0;",
    "&x;",
    "\u{1}",
    "xmlns:z=\"\"",
    "]]>",
    "--",
];

fn text(g: &mut Gen, out: &mut String) {
    for _ in 0..g.below(4) {
        out.push_str(g.pick(TEXT));
    }
}

fn attr_value(g: &mut Gen) -> String {
    let mut s = String::new();
    for _ in 0..g.below(4) {
        let p = g.pick(TEXT);
        s.push_str(if p == "\"" { "&quot;" } else { p });
    }
    s
}

fn element(g: &mut Gen, depth: usize, out: &mut String) {
    let name = g.pick(NAMES);
    out.push('<');
    out.push_str(name);
    // Declarations: usually bind what is used.
    if g.below(3) != 0 {
        out.push_str(&format!(" xmlns:x=\"{}\"", g.pick(URIS)));
    }
    if g.below(3) != 0 {
        out.push_str(&format!(" xmlns:y=\"{}\"", g.pick(URIS)));
    }
    if g.below(4) == 0 {
        out.push_str(&format!(" xmlns=\"{}\"", if g.below(4) == 0 { "" } else { g.pick(URIS) }));
    }
    let mut used: Vec<&str> = Vec::new();
    for _ in 0..g.below(4) {
        let a = g.pick(ATTRS);
        if used.contains(&a) && g.below(8) != 0 {
            continue;
        }
        used.push(a);
        let v = attr_value(g);
        if g.below(2) == 0 {
            out.push_str(&format!(" {a}=\"{v}\""));
        } else {
            out.push_str(&format!(" {a}='{}'", v.replace('\'', "&apos;")));
        }
    }
    if depth > 4 || g.below(4) == 0 {
        out.push_str("/>");
        return;
    }
    out.push('>');
    for _ in 0..g.below(5) {
        match g.below(8) {
            0 | 1 => element(g, depth + 1, out),
            2 => out.push_str(&format!("<![CDATA[{}]]>", g.pick(&["a<b", "&amp;", "", "]", "x\r\ny"]))),
            3 => out.push_str("<!-- c -->"),
            4 => out.push_str("<?pi data?>"),
            _ => text(g, out),
        }
    }
    out.push_str("</");
    out.push_str(name);
    out.push('>');
}

/// Document number `i` of the corpus.
pub fn doc(i: u64) -> String {
    let mut g = Gen::new(i + 1);
    let mut s = String::new();
    let decl = g.below(3) == 0;
    if decl {
        s.push_str("<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n");
    }
    let body_start = s.len();
    if g.below(4) == 0 {
        s.push_str("<!-- head -->");
    }
    element(&mut g, 0, &mut s);
    if g.below(4) == 0 {
        s.push_str("\n<?tail x?>");
    }
    if g.below(3) == 0 && s.len() > body_start {
        // One corruption after the declaration, on a character boundary.
        let mut at = body_start + g.below(s.len() - body_start);
        while !s.is_char_boundary(at) {
            at -= 1;
        }
        match g.below(3) {
            0 => {
                let c = g.pick(CORRUPT);
                s.insert_str(at, c);
            }
            1 => {
                let mut end = (at + 1 + g.below(3)).min(s.len());
                while !s.is_char_boundary(end) {
                    end += 1;
                }
                s.replace_range(at..end, "");
            }
            _ => {
                let c = g.pick(CORRUPT);
                let mut end = (at + 1).min(s.len());
                while !s.is_char_boundary(end) {
                    end += 1;
                }
                s.replace_range(at..end, c);
            }
        }
    }
    s
}

/// FNV-1a 64.
pub fn fnv(b: &[u8]) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for &x in b {
        h ^= x as u64;
        h = h.wrapping_mul(0x100_0000_01b3);
    }
    h
}

fn esc(s: &str) -> String {
    s.replace('\\', "\\\\").replace('\n', "\\n").replace('\r', "\\r").replace('\t', "\\t")
}

/// Canonical event text of a document per ooxmlscan's reader ("ERR" if refused).
pub fn canonical(src: &str) -> String {
    use ooxmlscan::xml::{Event, Reader, ns};
    let mut r = Reader::new(src);
    let mut out: Vec<String> = Vec::new();
    let mut text = String::new();
    let flush = |text: &mut String, out: &mut Vec<String>| {
        if !text.is_empty() {
            out.push(format!("T{}", esc(text)));
            text.clear();
        }
    };
    loop {
        match r.next() {
            Ok(None) => break,
            Ok(Some(Event::Start(t))) => {
                flush(&mut text, &mut out);
                let mut attrs: Vec<(String, String, String)> = t
                    .attrs
                    .iter()
                    .filter(|a| a.ns != ns::XMLNS)
                    .map(|a| (a.ns.to_string(), a.local.to_string(), a.value().to_string()))
                    .collect();
                attrs.sort();
                let mut line = format!("S{}|{}", t.ns, t.local);
                for (n, l, v) in attrs {
                    line.push_str(&format!(" {n}|{l}={}", esc(&v)));
                }
                out.push(line);
            }
            Ok(Some(Event::End(_))) => {
                flush(&mut text, &mut out);
                out.push("E".into());
            }
            Ok(Some(Event::Text(t))) => {
                if r.depth() > 0 {
                    text.push_str(&t.decode());
                }
            }
            Ok(Some(_)) => {}
            Err(_) => return "ERR".into(),
        }
    }
    flush(&mut text, &mut out);
    out.join("\n")
}
