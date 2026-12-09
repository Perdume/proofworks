//! The generated corpus the reader models are checked on (tests/corpus.rs) and the real
//! readers were recorded on (research/csvguard/record.py, via `examples/corpus.rs`).
//!
//! * `short`: every document of up to 6 characters over `a , " LF CR space \`.
//! * `delim`: every document of up to 6 characters over `a , ; TAB | LF "` that has at
//!   least one of `;`, TAB, `|` (papaparse's delimiter guess, pandas' blank lines).
//! * `table`: random tables written with random quoting, escaping, line breaks, BOMs, blank
//!   and whitespace lines, from a pool of awkward values (non-ASCII, JS and C whitespace).
//! * `mutant`: `table` documents with one to three random edits.
//! * `long`: tables of 11 to 40 rows (past papaparse's 10-row delimiter preview).
//!
//! Everything is deterministic (a fixed-seed splitmix64).
#![allow(dead_code)]

pub struct Family {
    pub name: &'static str,
    pub docs: Vec<String>,
}

pub fn families() -> Vec<Family> {
    vec![
        Family { name: "short", docs: exhaustive(&["a", ",", "\"", "\n", "\r", " ", "\\"], 6, &[]) },
        Family { name: "delim", docs: exhaustive(&["a", ",", ";", "\t", "|", "\n", "\""], 6, &[";", "\t", "|"]) },
        Family { name: "table", docs: (0..24_000).map(|i| table_doc(&mut Rng::new(0x7AB1E + i), false)).collect() },
        Family { name: "mutant", docs: (0..24_000).map(|i| mutant_doc(&mut Rng::new(0x3D7A + i))).collect() },
        Family { name: "long", docs: (0..3_000).map(|i| table_doc(&mut Rng::new(0x1046 + i), true)).collect() },
    ]
}

/// Every string of up to `max` symbols; when `need` is not empty, only those containing at
/// least one of `need`.
pub fn exhaustive(alphabet: &[&str], max: usize, need: &[&str]) -> Vec<String> {
    let mut out = Vec::new();
    for len in 0..=max {
        let total = alphabet.len().pow(len as u32);
        for mut n in 0..total {
            let mut idx = vec![0; len];
            for k in (0..len).rev() {
                idx[k] = n % alphabet.len();
                n /= alphabet.len();
            }
            if need.is_empty() || idx.iter().any(|&i| need.contains(&alphabet[i])) {
                out.push(idx.iter().map(|&i| alphabet[i]).collect());
            }
        }
    }
    out
}

pub struct Rng(u64);

impl Rng {
    pub fn new(seed: u64) -> Rng {
        Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ 0xD1B5_4A32_D192_ED03)
    }
    pub fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }
    pub fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }
    pub fn chance(&mut self, percent: usize) -> bool {
        self.below(100) < percent
    }
    pub fn pick<'a, T>(&mut self, xs: &'a [T]) -> &'a T {
        &xs[self.below(xs.len())]
    }
}

/// Pieces values are made of.
const TOKENS: &[&str] = &[
    "a", "b", "x y", "42", "-1.5", " ", "  ", "\t", ",", ";", "|", "\"", "\"\"", "\n", "\r\n", "\r", "\\", "\\\"",
    "é", "日本", "\u{a0}", "\u{feff}", "\u{2028}", "\u{0b}", "\u{0c}", "#", "'", "NA", "null", "true",
];

fn value(r: &mut Rng) -> String {
    let n = match r.below(10) {
        0 => 0,
        1..=5 => 1,
        6..=8 => 2,
        _ => 3,
    };
    (0..n).map(|_| *r.pick(TOKENS)).collect()
}

fn field(r: &mut Rng, v: &str, sloppy: bool) -> String {
    let special = v.contains([',', '"', '\n', '\r']);
    let quote = if special { !sloppy || r.chance(85) } else { r.chance(20) };
    let mut out = String::new();
    if quote {
        if r.chance(4) {
            out.push(' ');
        }
        out.push('"');
        let backslash = r.chance(6);
        for c in v.chars() {
            if c == '"' {
                out.push(if backslash { '\\' } else { '"' });
            }
            out.push(c);
        }
        out.push('"');
        if r.chance(3) {
            out.push(' ');
        }
    } else {
        out.push_str(v);
    }
    out
}

pub fn table_doc(r: &mut Rng, long: bool) -> String {
    let rows = if long { 11 + r.below(30) } else { 1 + r.below(8) };
    let cols = 1 + r.below(if long { 6 } else { 4 });
    let style = r.below(10);
    let breaks: &[&str] = match style {
        0..=4 => &["\n"],
        5..=7 => &["\r\n"],
        8 => &["\r"],
        _ => &["\n", "\r\n", "\r"],
    };
    let sloppy = r.chance(30);
    let mut out = String::new();
    if r.chance(5) {
        out.push('\u{feff}');
    }
    for i in 0..rows {
        let n = if r.chance(8) { (cols + r.below(3)).saturating_sub(1).max(1) } else { cols };
        let fields: Vec<String> = (0..n)
            .map(|_| {
                let v = value(r);
                field(r, &v, sloppy)
            })
            .collect();
        out.push_str(&fields.join(","));
        if i + 1 < rows || r.chance(70) {
            out.push_str(r.pick(breaks));
        }
        if i + 1 < rows && r.chance(6) {
            if r.chance(50) {
                out.push_str(r.pick(&[" ", "\t", "  "]));
            }
            out.push_str(r.pick(breaks));
        }
    }
    out
}

pub fn mutant_doc(r: &mut Rng) -> String {
    let mut chars: Vec<char> = table_doc(r, false).chars().collect();
    let edits = 1 + r.below(3);
    for _ in 0..edits {
        let at = r.below(chars.len() + 1);
        match r.below(3) {
            0 => chars.insert(at, *r.pick(&['"', ',', '\n', '\r', ' ', '\\', ';', '\t'])),
            1 if at < chars.len() => {
                chars.remove(at);
            }
            _ if at < chars.len() => {
                let c = chars[at];
                chars.insert(at, c);
            }
            _ => chars.push('"'),
        }
    }
    chars.into_iter().collect()
}
