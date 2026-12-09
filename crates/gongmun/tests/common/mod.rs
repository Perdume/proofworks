#![allow(dead_code)]
use gongmun::Options;

pub struct Example {
    pub line: usize,
    pub kind: String,
    pub rule: String,
    pub opts: Options,
    pub input: String,
    pub expected: String,
    pub source: String,
}

pub fn unescape(s: &str) -> String {
    let mut out = String::new();
    let mut it = s.chars();
    while let Some(c) = it.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match it.next() {
            Some('n') => out.push('\n'),
            Some('t') => out.push('\t'),
            Some('s') => out.push('\u{3000}'),
            Some('\\') => out.push('\\'),
            Some(o) => {
                out.push('\\');
                out.push(o);
            }
            None => out.push('\\'),
        }
    }
    out
}

pub fn opts(name: &str) -> Options {
    let frag = Options {
        require_end: false,
        ..Options::default()
    };
    match name {
        "doc" => Options::default(),
        "both" => Options {
            colon_both_sides: true,
            ..frag
        },
        "petition" => Options {
            petition: true,
            ..frag
        },
        _ => frag,
    }
}

pub fn examples() -> Vec<Example> {
    let data = include_str!("../data/examples.tsv");
    let mut v = Vec::new();
    for (n, line) in data.lines().enumerate() {
        if line.starts_with('#') || line.trim().is_empty() {
            continue;
        }
        let f: Vec<&str> = line.split('\t').collect();
        assert!(
            f.len() >= 6,
            "examples.tsv line {}: {} fields",
            n + 1,
            f.len()
        );
        v.push(Example {
            line: n + 1,
            kind: f[0].to_string(),
            rule: f[1].to_string(),
            opts: opts(f[2]),
            input: unescape(f[3]),
            expected: unescape(f[4]),
            source: f[5].to_string(),
        });
    }
    v
}

/// A small deterministic generator (xorshift64*).
pub struct Rng(pub u64);
impl Rng {
    pub fn next(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.0 = x;
        x.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }
    pub fn below(&mut self, n: u64) -> u64 {
        self.next() % n
    }
}
