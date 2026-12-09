//! Shared by the tests and `examples/corpus.rs`: a small JSON reader (the
//! upstream WPT files are read unmodified), the escape format of the oracle
//! record, the one-line renderings of each parser's output, and an RNG.
#![allow(dead_code)]

use mimeguard::go::GoMediaType;
use mimeguard::python::PyOutcome;
use std::path::PathBuf;

pub fn data(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/data").join(name)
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
            Json::Obj(kv) => kv.iter().find(|(a, _)| a == k).map(|(_, v)| v),
            _ => None,
        }
    }
    pub fn as_str(&self) -> Option<&str> {
        match self {
            Json::Str(s) => Some(s),
            _ => None,
        }
    }
    pub fn as_arr(&self) -> &[Json] {
        match self {
            Json::Arr(a) => a,
            _ => &[],
        }
    }
}

pub fn parse_json(src: &str) -> Json {
    let chars: Vec<char> = src.chars().collect();
    let mut p = 0;
    let v = value(&chars, &mut p);
    ws(&chars, &mut p);
    assert_eq!(p, chars.len(), "trailing JSON");
    v
}

fn ws(c: &[char], p: &mut usize) {
    while *p < c.len() && c[*p].is_whitespace() {
        *p += 1;
    }
}

fn value(c: &[char], p: &mut usize) -> Json {
    ws(c, p);
    match c[*p] {
        '{' => {
            *p += 1;
            let mut kv = Vec::new();
            ws(c, p);
            if c[*p] == '}' {
                *p += 1;
                return Json::Obj(kv);
            }
            loop {
                ws(c, p);
                let Json::Str(k) = value(c, p) else { panic!("key") };
                ws(c, p);
                assert_eq!(c[*p], ':');
                *p += 1;
                let v = value(c, p);
                kv.push((k, v));
                ws(c, p);
                if c[*p] == ',' {
                    *p += 1;
                } else {
                    assert_eq!(c[*p], '}');
                    *p += 1;
                    return Json::Obj(kv);
                }
            }
        }
        '[' => {
            *p += 1;
            let mut a = Vec::new();
            ws(c, p);
            if c[*p] == ']' {
                *p += 1;
                return Json::Arr(a);
            }
            loop {
                a.push(value(c, p));
                ws(c, p);
                if c[*p] == ',' {
                    *p += 1;
                } else {
                    assert_eq!(c[*p], ']');
                    *p += 1;
                    return Json::Arr(a);
                }
            }
        }
        '"' => {
            *p += 1;
            // UTF-16 code units, so \uD83D\uDE00 pairs join.
            let mut units: Vec<u16> = Vec::new();
            loop {
                let ch = c[*p];
                *p += 1;
                match ch {
                    '"' => break,
                    '\\' => {
                        let e = c[*p];
                        *p += 1;
                        let u = match e {
                            'u' => {
                                let h: String = c[*p..*p + 4].iter().collect();
                                *p += 4;
                                u16::from_str_radix(&h, 16).unwrap()
                            }
                            'n' => 10,
                            't' => 9,
                            'r' => 13,
                            'b' => 8,
                            'f' => 12,
                            '/' => b'/' as u16,
                            '\\' => b'\\' as u16,
                            '"' => b'"' as u16,
                            _ => panic!("escape {e}"),
                        };
                        units.push(u);
                    }
                    _ => {
                        let mut buf = [0u16; 2];
                        units.extend_from_slice(ch.encode_utf16(&mut buf));
                    }
                }
            }
            Json::Str(String::from_utf16(&units).expect("lone surrogate in JSON"))
        }
        't' => {
            *p += 4;
            Json::Bool(true)
        }
        'f' => {
            *p += 5;
            Json::Bool(false)
        }
        'n' => {
            *p += 4;
            Json::Null
        }
        _ => {
            let st = *p;
            while *p < c.len() && matches!(c[*p], '-' | '+' | '.' | 'e' | 'E' | '0'..='9') {
                *p += 1;
            }
            Json::Num(c[st..*p].iter().collect::<String>().parse().unwrap())
        }
    }
}

pub fn load(name: &str) -> Json {
    parse_json(&std::fs::read_to_string(data(name)).unwrap())
}

/// (input, output) of WPT `mime-types.json` + `generated-mime-types.json`.
pub fn wpt_parse_cases() -> Vec<(String, Option<String>, Json)> {
    let mut out = Vec::new();
    for f in ["mime-types.json", "generated-mime-types.json"] {
        for e in load(f).as_arr() {
            if let Some(input) = e.get("input").and_then(Json::as_str) {
                let output = e.get("output").and_then(Json::as_str).map(String::from);
                out.push((input.to_string(), output, e.clone()));
            }
        }
    }
    out
}

/// Isomorphic encode, if every code point is at most U+00FF.
pub fn latin1(s: &str) -> Option<Vec<u8>> {
    s.chars().map(|c| u8::try_from(c as u32).ok()).collect()
}

// ------------------------------------------------------- record format

/// Escape bytes: printable ASCII except `\` as is, everything else `\xHH`.
pub fn esc(b: &[u8]) -> String {
    let mut s = String::with_capacity(b.len());
    for &c in b {
        if (0x21..=0x7E).contains(&c) && c != b'\\' {
            s.push(c as char);
        } else {
            s.push_str(&format!("\\x{c:02x}"));
        }
    }
    s
}

pub fn unesc(s: &str) -> Vec<u8> {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'\\' {
            assert_eq!(b[i + 1], b'x', "bad escape in {s:?}");
            out.push(u8::from_str_radix(std::str::from_utf8(&b[i + 2..i + 4]).unwrap(), 16).unwrap());
            i += 4;
        } else {
            out.push(b[i]);
            i += 1;
        }
    }
    out
}

/// Go result as one line: `ok <mt>[ <k>=<v>]*` or `err:<code>[ <mt>]`.
pub fn go_line(r: &GoMediaType) -> String {
    match r.err {
        Some(e) => {
            let mut s = format!("err:{}", e.code());
            if !r.mediatype.is_empty() {
                s.push(' ');
                s.push_str(&esc(&r.mediatype));
            }
            s
        }
        None => {
            let mut s = format!("ok {}", esc(&r.mediatype));
            for (k, v) in r.params.as_ref().unwrap() {
                s.push(' ');
                s.push_str(&esc(k));
                s.push('=');
                s.push_str(&esc(v));
            }
            s
        }
    }
}

/// Python result as one line: `<content type> cs:<charset>`, `<content type> nocs`
/// or `<content type> exc:ValueError`.
pub fn py_line(r: &PyOutcome) -> Option<String> {
    match r {
        PyOutcome::Unmodeled => None,
        PyOutcome::RaisesValueError { content_type } => Some(format!("{} exc:ValueError", esc(content_type))),
        PyOutcome::Modeled { content_type, charset } => Some(match charset {
            Some(c) => format!("{} cs:{}", esc(content_type), esc(c)),
            None => format!("{} nocs", esc(content_type)),
        }),
    }
}

/// WHATWG result as one line: `ok <serialization>` or `fail`.
pub fn whatwg_line(input: &[u8]) -> String {
    match mimeguard::parse_bytes(input) {
        Some(m) => format!("ok {}", esc(&m.to_bytes())),
        None => String::from("fail"),
    }
}

pub struct Record {
    pub input: Vec<u8>,
    pub go: String,
    pub py: String,
    pub node: String,
}

pub fn read_record() -> Vec<Record> {
    let text = std::fs::read_to_string(data("oracle-record.tsv")).expect("tests/data/oracle-record.tsv (make oracles)");
    text.lines()
        .filter(|l| !l.starts_with('#'))
        .map(|l| {
            let f: Vec<&str> = l.split('\t').collect();
            assert_eq!(f.len(), 4, "record line {l:?}");
            Record { input: unesc(f[0]), go: f[1].to_string(), py: f[2].to_string(), node: f[3].to_string() }
        })
        .collect()
}

// ----------------------------------------------------------------- RNG

pub struct Rng(u64);

impl Rng {
    pub fn new(seed: u64) -> Self {
        Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1)
    }
    pub fn next(&mut self) -> u64 {
        // xorshift64*
        let mut x = self.0;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.0 = x;
        x.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }
    pub fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }
    pub fn pick<'a, T>(&mut self, xs: &'a [T]) -> &'a T {
        &xs[self.below(xs.len())]
    }
    pub fn chance(&mut self, num: u64, den: u64) -> bool {
        self.next() % den < num
    }
}

pub mod reference;
pub mod values;
