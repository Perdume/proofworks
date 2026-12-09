//! Shared helpers: the specification file formats and a small JSON reader.
#![allow(dead_code)]

use mdparse::Options;

pub const DATA: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/data");

pub fn read(name: &str) -> String {
    std::fs::read_to_string(format!("{DATA}/{name}")).unwrap_or_else(|e| panic!("{name}: {e}"))
}

/// One example of a specification.
#[derive(Clone, Debug)]
pub struct Example {
    pub number: usize,
    pub section: String,
    pub markdown: String,
    pub html: String,
    /// Extensions named after `example` in a `spec.txt` file (empty for spec.json).
    pub extensions: Vec<String>,
    pub line: usize,
}

/// Examples of a cmark-style `spec.txt` (the format `test/spec_tests.py` reads), including
/// `disabled` ones.
pub fn spec_txt(text: &str) -> Vec<Example> {
    let fence = "`".repeat(32);
    let mut out = Vec::new();
    let (mut state, mut section, mut md, mut html) = (0, String::new(), String::new(), String::new());
    let mut ext: Vec<String> = Vec::new();
    let mut start = 0;
    for (i, line) in text.split_inclusive('\n').enumerate() {
        let l = line.trim();
        if l.starts_with(&format!("{fence} example")) {
            state = 1;
            ext = l[fence.len() + " example".len()..].split_whitespace().map(String::from).collect();
            start = i + 1;
        } else if l == fence {
            state = 0;
            out.push(Example {
                number: out.len() + 1,
                section: section.clone(),
                markdown: md.replace('→', "\t"),
                html: html.replace('→', "\t"),
                extensions: ext.clone(),
                line: start,
            });
            md.clear();
            html.clear();
        } else if l == "." && state == 1 {
            state = 2;
        } else if state == 1 {
            md.push_str(line);
        } else if state == 2 {
            html.push_str(line);
        } else if state == 0 && line.starts_with('#') {
            let t = line.trim_start_matches('#');
            if t.starts_with(' ') {
                section = t.trim().to_string();
            }
        }
    }
    out
}

/// Options for a `spec.txt` example of cmark-gfm: its listed extensions (`disabled` examples
/// are the task list ones), raw HTML passed through, and cmark-gfm's `<strong>` collapsing.
pub fn gfm_options(ext: &[String]) -> Options {
    let mut o = Options { gfm_strong: true, ..Options::commonmark() };
    for e in ext {
        match e.as_str() {
            "table" => o.tables = true,
            "strikethrough" => o.strikethrough = true,
            "autolink" => o.autolinks = true,
            "tagfilter" => o.tagfilter = true,
            "footnotes" => o.footnotes = true,
            "tasklist" | "disabled" => o.tasklists = true,
            other => panic!("unknown extension {other}"),
        }
    }
    o
}

/// cmark-gfm's renderer writes `<input type="checkbox" disabled="" />` where the GFM
/// specification writes `<input disabled="" type="checkbox">`; rewrite the first into the
/// second (and nothing else).
pub fn canonical_checkbox(html: &str) -> String {
    html.replace(
        "<input type=\"checkbox\" checked=\"\" disabled=\"\" />",
        "<input checked=\"\" disabled=\"\" type=\"checkbox\">",
    )
    .replace("<input type=\"checkbox\" disabled=\"\" />", "<input disabled=\"\" type=\"checkbox\">")
}

// ---------------------------------------------------------------- JSON

#[derive(Clone, Debug, PartialEq)]
pub enum Json {
    Null,
    Bool(bool),
    Num(f64),
    Str(String),
    Arr(Vec<Json>),
    Obj(Vec<(String, Json)>),
}

impl Json {
    pub fn get(&self, k: &str) -> Option<&Json> {
        match self {
            Json::Obj(v) => v.iter().find(|(a, _)| a == k).map(|(_, b)| b),
            _ => None,
        }
    }
    pub fn str(&self) -> &str {
        match self {
            Json::Str(s) => s,
            _ => panic!("not a string: {self:?}"),
        }
    }
    pub fn num(&self) -> f64 {
        match self {
            Json::Num(n) => *n,
            _ => panic!("not a number: {self:?}"),
        }
    }
    pub fn arr(&self) -> &[Json] {
        match self {
            Json::Arr(v) => v,
            _ => panic!("not an array: {self:?}"),
        }
    }
}

pub fn json(s: &str) -> Json {
    let b = s.as_bytes();
    let mut i = 0;
    let v = value(b, &mut i);
    ws(b, &mut i);
    assert_eq!(i, b.len(), "trailing JSON");
    v
}

fn ws(b: &[u8], i: &mut usize) {
    while *i < b.len() && matches!(b[*i], b' ' | b'\t' | b'\n' | b'\r') {
        *i += 1;
    }
}

fn hex4(b: &[u8], i: usize) -> u32 {
    u32::from_str_radix(std::str::from_utf8(&b[i..i + 4]).unwrap(), 16).unwrap()
}

fn value(b: &[u8], i: &mut usize) -> Json {
    ws(b, i);
    match b[*i] {
        b'{' => {
            *i += 1;
            let mut v = Vec::new();
            ws(b, i);
            if b[*i] == b'}' {
                *i += 1;
                return Json::Obj(v);
            }
            loop {
                ws(b, i);
                let Json::Str(k) = value(b, i) else { panic!("key") };
                ws(b, i);
                assert_eq!(b[*i], b':');
                *i += 1;
                let x = value(b, i);
                v.push((k, x));
                ws(b, i);
                match b[*i] {
                    b',' => *i += 1,
                    b'}' => {
                        *i += 1;
                        return Json::Obj(v);
                    }
                    c => panic!("object: {}", c as char),
                }
            }
        }
        b'[' => {
            *i += 1;
            let mut v = Vec::new();
            ws(b, i);
            if b[*i] == b']' {
                *i += 1;
                return Json::Arr(v);
            }
            loop {
                v.push(value(b, i));
                ws(b, i);
                match b[*i] {
                    b',' => *i += 1,
                    b']' => {
                        *i += 1;
                        return Json::Arr(v);
                    }
                    c => panic!("array: {}", c as char),
                }
            }
        }
        b'"' => {
            *i += 1;
            let mut s = Vec::new();
            loop {
                let c = b[*i];
                *i += 1;
                match c {
                    b'"' => return Json::Str(String::from_utf8(s).unwrap()),
                    b'\\' => {
                        let e = b[*i];
                        *i += 1;
                        let ch = match e {
                            b'n' => '\n',
                            b't' => '\t',
                            b'r' => '\r',
                            b'b' => '\u{8}',
                            b'f' => '\u{c}',
                            b'/' => '/',
                            b'\\' => '\\',
                            b'"' => '"',
                            b'u' => {
                                let mut cp = hex4(b, *i);
                                *i += 4;
                                if (0xD800..0xDC00).contains(&cp) && b[*i] == b'\\' && b[*i + 1] == b'u' {
                                    let lo = hex4(b, *i + 2);
                                    *i += 6;
                                    cp = 0x10000 + ((cp - 0xD800) << 10) + (lo - 0xDC00);
                                }
                                char::from_u32(cp).unwrap_or('\u{FFFD}')
                            }
                            c => panic!("escape {}", c as char),
                        };
                        let mut buf = [0u8; 4];
                        s.extend_from_slice(ch.encode_utf8(&mut buf).as_bytes());
                    }
                    _ => s.push(c),
                }
            }
        }
        b't' => {
            *i += 4;
            Json::Bool(true)
        }
        b'f' => {
            *i += 5;
            Json::Bool(false)
        }
        b'n' => {
            *i += 4;
            Json::Null
        }
        _ => {
            let st = *i;
            while *i < b.len() && matches!(b[*i], b'-' | b'+' | b'.' | b'e' | b'E' | b'0'..=b'9') {
                *i += 1;
            }
            Json::Num(std::str::from_utf8(&b[st..*i]).unwrap().parse().unwrap())
        }
    }
}

/// The CommonMark examples of `spec.json`.
pub fn commonmark_examples() -> Vec<Example> {
    json(&read("commonmark-spec-0.31.2.json"))
        .arr()
        .iter()
        .map(|e| Example {
            number: e.get("example").unwrap().num() as usize,
            section: e.get("section").unwrap().str().to_string(),
            markdown: e.get("markdown").unwrap().str().to_string(),
            html: e.get("html").unwrap().str().to_string(),
            extensions: Vec::new(),
            line: e.get("start_line").unwrap().num() as usize,
        })
        .collect()
}

pub fn show_failures() -> bool {
    std::env::var_os("MDPARSE_SHOW").is_some()
}

pub fn report(name: &str, e: &Example, got: &str) {
    if show_failures() {
        eprintln!(
            "--- {name} example {} (line {}, {}) {:?}\n--- markdown:\n{}--- expected:\n{}--- got:\n{}",
            e.number, e.line, e.section, e.extensions, e.markdown, e.html, got
        );
    }
}
