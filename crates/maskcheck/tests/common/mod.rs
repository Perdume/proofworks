//! Shared by the gate's tests: fixture paths, PGM reading, a small JSON reader.
#![allow(dead_code)]

use std::path::PathBuf;

pub fn data(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/data")
        .join(name)
}

pub fn read(name: &str) -> Vec<u8> {
    std::fs::read(data(name)).unwrap_or_else(|e| panic!("{name}: {e}"))
}

/// A P5 greymap: (w, h, pixels).
pub fn pgm(name: &str) -> (usize, usize, Vec<u8>) {
    let b = read(name);
    let mut parts = b.splitn(4, |&c| c == b'\n');
    assert_eq!(parts.next(), Some(&b"P5"[..]), "{name}");
    let wh = std::str::from_utf8(parts.next().unwrap()).unwrap();
    let mut it = wh.split_whitespace().map(|v| v.parse::<usize>().unwrap());
    let (w, h) = (it.next().unwrap(), it.next().unwrap());
    assert_eq!(parts.next(), Some(&b"255"[..]));
    let px = parts.next().unwrap().to_vec();
    assert_eq!(px.len(), w * h, "{name}");
    (w, h, px)
}

/// Tab-separated lines, comments (`#`) and blank lines skipped.
pub fn tsv(name: &str) -> Vec<Vec<String>> {
    String::from_utf8(read(name))
        .unwrap()
        .lines()
        .filter(|l| !l.starts_with('#') && !l.trim().is_empty())
        .map(|l| l.split('\t').map(str::to_string).collect())
        .collect()
}

#[derive(Debug, Clone, PartialEq)]
pub enum J {
    Null,
    Bool(bool),
    Num(f64),
    Str(String),
    Arr(Vec<J>),
    Obj(Vec<(String, J)>),
}

impl J {
    pub fn get(&self, k: &str) -> &J {
        match self {
            J::Obj(m) => m
                .iter()
                .find(|(a, _)| a == k)
                .map(|(_, v)| v)
                .unwrap_or(&J::Null),
            _ => &J::Null,
        }
    }
    pub fn str(&self) -> &str {
        match self {
            J::Str(s) => s,
            _ => panic!("not a string: {self:?}"),
        }
    }
    pub fn num(&self) -> f64 {
        match self {
            J::Num(n) => *n,
            _ => panic!("not a number: {self:?}"),
        }
    }
    pub fn arr(&self) -> &[J] {
        match self {
            J::Arr(a) => a,
            _ => panic!("not an array: {self:?}"),
        }
    }
    pub fn obj_mut(&mut self) -> &mut Vec<(String, J)> {
        match self {
            J::Obj(m) => m,
            _ => panic!("not an object"),
        }
    }
    pub fn dump(&self) -> String {
        match self {
            J::Null => "null".into(),
            J::Bool(b) => b.to_string(),
            J::Num(n) => format!("{n}"),
            J::Str(s) => {
                let mut o = String::from("\"");
                for c in s.chars() {
                    match c {
                        '"' => o.push_str("\\\""),
                        '\\' => o.push_str("\\\\"),
                        c if (c as u32) < 0x20 => o.push_str(&format!("\\u{:04x}", c as u32)),
                        c => o.push(c),
                    }
                }
                o + "\""
            }
            J::Arr(a) => format!("[{}]", a.iter().map(J::dump).collect::<Vec<_>>().join(",")),
            J::Obj(m) => format!(
                "{{{}}}",
                m.iter()
                    .map(|(k, v)| format!("{}:{}", J::Str(k.clone()).dump(), v.dump()))
                    .collect::<Vec<_>>()
                    .join(",")
            ),
        }
    }
}

pub fn json(s: &str) -> J {
    let b: Vec<char> = s.chars().collect();
    let mut i = 0;
    let v = val(&b, &mut i);
    ws(&b, &mut i);
    assert_eq!(i, b.len(), "trailing text");
    v
}

fn ws(b: &[char], i: &mut usize) {
    while *i < b.len() && b[*i].is_ascii_whitespace() {
        *i += 1;
    }
}

fn val(b: &[char], i: &mut usize) -> J {
    ws(b, i);
    match b[*i] {
        '{' => {
            *i += 1;
            let mut m = Vec::new();
            loop {
                ws(b, i);
                if b[*i] == '}' {
                    *i += 1;
                    return J::Obj(m);
                }
                if b[*i] == ',' {
                    *i += 1;
                    continue;
                }
                let J::Str(k) = val(b, i) else { panic!("key") };
                ws(b, i);
                assert_eq!(b[*i], ':');
                *i += 1;
                m.push((k, val(b, i)));
            }
        }
        '[' => {
            *i += 1;
            let mut a = Vec::new();
            loop {
                ws(b, i);
                if b[*i] == ']' {
                    *i += 1;
                    return J::Arr(a);
                }
                if b[*i] == ',' {
                    *i += 1;
                    continue;
                }
                a.push(val(b, i));
            }
        }
        '"' => {
            *i += 1;
            let mut s = String::new();
            while b[*i] != '"' {
                if b[*i] == '\\' {
                    *i += 1;
                    match b[*i] {
                        'n' => s.push('\n'),
                        't' => s.push('\t'),
                        'r' => s.push('\r'),
                        'b' => s.push('\u{8}'),
                        'f' => s.push('\u{c}'),
                        'u' => {
                            let h: String = b[*i + 1..*i + 5].iter().collect();
                            let mut c = u32::from_str_radix(&h, 16).unwrap();
                            *i += 4;
                            if (0xD800..0xDC00).contains(&c) {
                                let l: String = b[*i + 3..*i + 7].iter().collect();
                                c = 0x10000
                                    + ((c - 0xD800) << 10)
                                    + (u32::from_str_radix(&l, 16).unwrap() - 0xDC00);
                                *i += 6;
                            }
                            s.push(char::from_u32(c).unwrap());
                        }
                        c => s.push(c),
                    }
                } else {
                    s.push(b[*i]);
                }
                *i += 1;
            }
            *i += 1;
            J::Str(s)
        }
        't' => {
            *i += 4;
            J::Bool(true)
        }
        'f' => {
            *i += 5;
            J::Bool(false)
        }
        'n' => {
            *i += 4;
            J::Null
        }
        _ => {
            let st = *i;
            while *i < b.len() && "+-0123456789.eE".contains(b[*i]) {
                *i += 1;
            }
            J::Num(b[st..*i].iter().collect::<String>().parse().unwrap())
        }
    }
}
