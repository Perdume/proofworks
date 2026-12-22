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
//! * `big`: a few large documents at the readers' size limits (Python's 131,072-character
//!   field limit, pandas' 262,144-byte data chunks and its row chunks).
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
        Family { name: "big", docs: big_docs() },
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
    "a", "b", "x y", "42", "-1.5", " ", "  ", "\t", ",", ";", "|", "\"", "\"\"", "\n", "\r\n", "\r", "\\", "\\\"", "é",
    "日本", "\u{a0}", "\u{feff}", "\u{2028}", "\u{0b}", "\u{0c}", "#", "'", "NA", "null", "true", "\0", "\u{1e}",
];

pub fn value(r: &mut Rng) -> String {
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
            0 => chars.insert(at, *r.pick(&['"', ',', '\n', '\r', ' ', '\\', ';', '\t', '\0'])),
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

/// Documents at the size limits the small families cannot reach.
pub fn big_docs() -> Vec<String> {
    let x = |n: usize| "x".repeat(n);
    let mut docs = vec![
        // Python's field limit: 131,072 characters are fine, one more is an error.
        format!("a,{}\nb,c\n", x(131_072)),
        format!("a,{}\nb,c\n", x(131_073)),
        format!("a,\"{}\"\nb,c\n", x(131_073)),
        // A BOM where pandas' second data chunk starts, inside the first line.
        format!("{}\u{feff}y\n", x(262_144)),
        // The same with a character of two bytes before it: the chunks are counted in bytes.
        format!("é{}\u{feff}y\n", x(262_142)),
        // Rows of three-byte characters: byte 262,144 is the second one of a character.
        "이름,전화\n".repeat(20_000),
        // Rows that start with blanks: every chunk starts after one or two blanks of a row, and
        // pandas loses those.
        "   a,b\n".repeat(40_000),
        "     이름,전화\n".repeat(30_000),
    ];
    // Many rows with awkward content across pandas' 262,144-byte chunk boundary: a
    // quoted line break, a lone-CR line followed by a whitespace line, blank lines.
    let mut r = Rng::new(0xB16);
    for variant in 0..3 {
        let mut d = String::new();
        while d.chars().count() < 262_144 - 40 {
            d.push_str(&format!("{},{}\n", r.below(1000), r.below(1000)));
        }
        while d.chars().count() < 262_144 - 3 + variant * 2 {
            d.push('z');
        }
        d.push_str(match variant {
            0 => "\"q\nq\",1\n  a,b\n\n",
            1 => "\r  a,b\nc,d\n",
            _ => ",\r  a\n9,9\n",
        });
        for _ in 0..200 {
            d.push_str(&format!("{},{}\n", r.below(1000), r.below(1000)));
        }
        docs.push(d);
    }
    // More rows than one pandas call reads (64 columns: 8,192 rows per call): a long row
    // and a short row right after the first call boundary.
    for extra in [1usize, 0] {
        let row = |n: usize| vec!["1"; n].join(",") + "\n";
        let mut d = String::new();
        for _ in 0..8_192 {
            d.push_str(&row(64));
        }
        d.push_str(&row(if extra == 1 { 65 } else { 60 }));
        for _ in 0..50 {
            d.push_str(&row(64));
        }
        docs.push(d);
    }
    docs
}

/// Pieces of the values that [`chunk_doc`] puts where a chunk starts.
const EDGE_TOKENS: &[&str] = &[" ", "  ", "\t", "\u{feff}", "\u{feff}", "a", "é", "한글", ",", "\n", "\""];

/// A table that is awkward where pandas' second or third data chunk starts (every 262,144
/// bytes): rows that start with blanks, and U+FEFF, also inside a first row that is longer
/// than the chunk. The text before is of one to four bytes a character.
pub fn chunk_doc(r: &mut Rng) -> String {
    const CHUNK: usize = 262_144;
    let letter = *r.pick(&["x", "é", "한", "😀"]);
    let brk = *r.pick(&["\n", "\n", "\r\n"]);
    let strict = r.chance(40); // empty values quoted, no line break at the end
    // In a first row that long, so many fields that none is over Python's field limit.
    let first = if r.chance(40) { CHUNK * (1 + r.below(2)) - r.below(8) } else { 0 };
    let long = first.div_ceil(131_000 * letter.len());
    let cols = long.max(1 + r.below(4));
    let cell = |r: &mut Rng, v: String| {
        let blank = v.chars().all(|c| c == ' ' || c == '\t');
        if v.contains([',', '\n', '"']) || (cols == 1 && blank) || (strict && v.is_empty()) || r.chance(10) {
            format!("\"{}\"", v.replace('"', "\"\""))
        } else {
            v
        }
    };
    let edge = |r: &mut Rng| -> String { (0..r.below(5)).map(|_| *r.pick(EDGE_TOKENS)).collect() };
    let row = |r: &mut Rng, out: &mut String| {
        for j in 0..cols {
            let blanks = if j == 0 && r.chance(60) { &"    \t    "[r.below(9)..] } else { "" };
            let v = format!("{blanks}{}", edge(r));
            out.push_str(if j > 0 { "," } else { "" });
            out.push_str(&cell(r, v));
        }
        out.push_str(brk);
    };
    // Rows of text, the last one made to end at byte `to`.
    let fill = |r: &mut Rng, out: &mut String, to: usize| {
        while to - out.len() > 8_000 {
            if r.chance(10) {
                row(r, out);
            }
            let text = letter.repeat(1 + r.below(6_000 / (cols * letter.len())));
            out.push_str(&vec![text; cols].join(","));
            out.push_str(brk);
        }
        out.push_str(&"z,".repeat(cols - 1));
        out.push_str(&"z".repeat(to - out.len() - brk.len()));
        out.push_str(brk);
    };
    let mut out = String::new();
    if first > 0 {
        for f in 1..=long {
            let quote = if r.chance(30) { "\"" } else { "" };
            out.push_str(if f > 1 { "," } else { "" });
            out.push_str(quote);
            let end = first * f / long;
            out.push_str(&letter.repeat((end - out.len()) / letter.len()));
            out.push_str(&"z".repeat(end - out.len()));
            if f == long {
                (0..1 + r.below(4)).for_each(|_| out.push_str(r.pick(&[" ", "\u{feff}", "\u{feff}", "a", "한"])));
            }
            out.push_str(quote);
        }
        for _ in long..cols {
            let v = edge(r);
            out.push(',');
            out.push_str(&cell(r, v));
        }
        out.push_str(brk);
    } else {
        let to = CHUNK - r.below(8);
        fill(r, &mut out, to);
    }
    (0..r.below(4)).for_each(|_| row(r, &mut out));
    if r.chance(30) {
        let to = ((out.len() + 1_000) / CHUNK + 1) * CHUNK - r.below(8);
        fill(r, &mut out, to);
        (0..1 + r.below(4)).for_each(|_| row(r, &mut out));
    }
    if strict {
        out.truncate(out.len() - brk.len());
    }
    out
}
