//! The generated corpus behind `tests/data/oracle-record.tsv`.
//!
//! The record holds, for every file generated here, a fingerprint of what each of the six
//! real loaders made of it. The research recorder (`research/dotenv-canon/record.py`) writes
//! these files to disk through `examples/corpus.rs`, runs the loaders, and stores the
//! fingerprints; `tests/corpus.rs` regenerates the same files in memory and requires the Rust
//! models to reproduce every fingerprint. Change nothing here without re-recording.
//!
//! Every file is valid UTF-8 without NUL bytes, and only uses keys that are not set in the
//! clean environment the loaders run in.

#![allow(dead_code)]

pub struct Family {
    pub name: &'static str,
    pub cases: Vec<String>,
}

pub fn families() -> Vec<Family> {
    vec![
        Family { name: "value", cases: value_exhaustive() },
        Family { name: "line", cases: line_structure() },
        Family { name: "space", cases: whitespace() },
        Family { name: "pair", cases: pairs() },
        Family { name: "random", cases: random(0x5eed_d07e, 20_000) },
        Family { name: "char", cases: chars() },
        Family { name: "interp", cases: interp() },
    ]
}

/// Code points tried in every position: C0/C1 controls and Latin-1 (Go's byte-as-rune key
/// check), every Unicode space and line separator, a few letters, marks and numbers that the
/// Unicode tables disagree on, and an even sample of the rest of the code space.
pub fn char_sample() -> Vec<char> {
    let mut cs: Vec<char> = (1u32..=0x100).filter_map(char::from_u32).collect();
    for c in [
        0x0345, 0x02b0, 0x0300, 0x0363, 0x0903, 0x093e, 0x0e31, 0x16ee, 0x1680, 0x180e, 0x2000, 0x200a, 0x200b, 0x200c,
        0x200d, 0x2028, 0x2029, 0x202f, 0x205f, 0x2060, 0x2160, 0x2189, 0x2460, 0x24b6, 0x3000, 0x3007, 0x3021, 0xfeff,
        0xff10, 0xff21, 0x1d7ce, 0x1f100, 0x1f600, 0x10ffff, 0x017f, 0x212a, 0x0130, 0x0131,
    ] {
        cs.push(char::from_u32(c).unwrap());
    }
    let mut c = 0x101u32;
    while c < 0x30000 {
        if let Some(ch) = char::from_u32(c) {
            cs.push(ch);
        }
        c += 211;
    }
    cs
}

/// Each sampled code point in eight places: start and end of a key, alone and in the middle
/// of an unquoted value, inside single and double quotes, in an inline and a full-line comment.
pub fn chars() -> Vec<String> {
    let mut out = Vec::new();
    for c in char_sample() {
        out.push(format!("K{c}=1\nZ=9\n"));
        out.push(format!("{c}K=1\nZ=9\n"));
        out.push(format!("A={c}\nZ=9\n"));
        out.push(format!("A=x{c}y\nZ=9\n"));
        out.push(format!("A='x{c}y'\nZ=9\n"));
        out.push(format!("A=\"x{c}y\"\nZ=9\n"));
        out.push(format!("A=x #{c}\nZ=9\n"));
        out.push(format!("#{c}\nZ=9\n"));
    }
    out
}

/// Interpolation: every sequence of at most four tokens of the reference syntaxes as an
/// unquoted value (at most three in double quotes), with A set, E set to "" and others unset;
/// then random nested Compose-style templates.
pub fn interp() -> Vec<String> {
    const T: [&str; 11] = ["$", "{", "}", "A", "E", "a", ":", "-", "+", "?", "x"];
    let mut out = Vec::new();
    for len in 0..=4u32 {
        for n in 0..T.len().pow(len) {
            let mut s = String::new();
            for d in (0..len).rev() {
                s.push_str(T[n / T.len().pow(d) % T.len()]);
            }
            out.push(format!("A=1\nE=\nV={s}\n"));
            if len <= 3 {
                out.push(format!("A=1\nE=\nV=\"{s}\"\n"));
            }
        }
    }
    let mut r = Rng(0x1e7e_5eed);
    for _ in 0..3000 {
        let t = template(&mut r, 0);
        let q = r.pick(&["", "\"", "'"]);
        out.push(format!("A=1\nE=\nV={q}{t}{q}\nW=${{V}}\n"));
    }
    out
}

fn template(r: &mut Rng, depth: usize) -> String {
    let name = |r: &mut Rng| r.pick(&["A", "E", "U", "a", "_A"]).to_string();
    let choice = if depth > 3 { r.below(3) } else { r.below(12) };
    match choice {
        0 => String::from(r.pick(&["x", "", "-", "}", ":", "{", "$$", "\\$"])),
        1 => format!("${}", name(r)),
        2 => format!("${{{}}}", name(r)),
        3..=8 => {
            let op = r.pick(&[":-", "-", ":+", "+", "?", ":?"]);
            format!("${{{}{}{}}}", name(r), op, template(r, depth + 1))
        }
        _ => format!("{}{}", template(r, depth + 1), template(r, depth + 1)),
    }
}

/// `B=y`, then `A=` followed by every sequence of at most four tokens, then `C=z`.
/// The tokens are the characters every loader treats specially, plus two ordinary ones.
pub fn value_exhaustive() -> Vec<String> {
    const T: [&str; 13] = ["x", "B", " ", "#", "'", "\"", "`", "\\", "$", "{", "}", "n", "\n"];
    let mut out = Vec::new();
    for len in 0..=4u32 {
        for n in 0..T.len().pow(len) {
            // base-13 digits of n, most significant first
            let mut s = String::new();
            for d in (0..len).rev() {
                s.push_str(T[n / T.len().pow(d) % T.len()]);
            }
            out.push(format!("B=y\nA={s}\nC=z\n"));
        }
    }
    out
}

/// Prefix x key x separator x value, followed by `Z=9` to show what a line swallows.
pub fn line_structure() -> Vec<String> {
    const P: [&str; 7] = ["", " ", "\t", "export ", "export\t", "export  ", "export"];
    const K: [&str; 18] = [
        "A",
        "a",
        "_A",
        "A1",
        "1A",
        "A.B",
        "A-B",
        "A:B",
        "A B",
        "\u{c4}",
        "caf\u{e9}",
        "\u{fc}ber",
        "export",
        "__proto__",
        "'A'",
        "\"A\"",
        "#A",
        "A#",
    ];
    const S: [&str; 10] = ["=", " =", "= ", " = ", "\t=\t", ":", ": ", " :", "==", "=\t"];
    const V: [&str; 6] = ["", "1", "1 ", " 1", "'1'", "\"1\""];
    let mut out = Vec::new();
    for p in P {
        for k in K {
            for s in S {
                for v in V {
                    out.push(format!("{p}{k}{s}{v}\nZ=9\n"));
                }
            }
        }
    }
    out
}

/// One special character inserted at every position of a small file, plus whole-file
/// line-ending rewrites.
pub fn whitespace() -> Vec<String> {
    const BASE: &str = "A=1\nB=\"2\"\nC='3'\nD=4 # c\nE=\n";
    const SPECIAL: [&str; 16] = [
        "\u{feff}", "\r", "\r\n", "\u{a0}", "\u{2028}", "\u{2029}", "\u{3000}", "\u{1680}", "\u{b}", "\u{c}", "\u{1c}",
        "\u{85}", "\t", " ", "\u{200b}", "\u{7f}",
    ];
    let mut out = Vec::new();
    let cuts: Vec<usize> = (0..=BASE.len()).filter(|&i| BASE.is_char_boundary(i)).collect();
    for sp in SPECIAL {
        for &i in &cuts {
            out.push(format!("{}{}{}", &BASE[..i], sp, &BASE[i..]));
        }
    }
    for nl in ["\r\n", "\r", "\u{2028}", "\n\n", "\n \n"] {
        out.push(BASE.replace('\n', nl));
        out.push(BASE.trim_end_matches('\n').replace('\n', nl));
    }
    out
}

/// Every ordered pair of lines from a pool of constructs that interact across lines
/// (references, duplicates, multi-line quotes, comments, bare keys).
pub fn pairs() -> Vec<String> {
    const L: [&str; 46] = [
        "A=1\n",
        "A=2\n",
        "B=$A\n",
        "B=${A}\n",
        "B=\"${A}\"\n",
        "B='${A}'\n",
        "B=${A:-d}\n",
        "B=${A-d}\n",
        "B=${A:+s}\n",
        "B=${A?e}\n",
        "B=\\$A\n",
        "B=$$A\n",
        "A\n",
        "A=\n",
        "A=''\n",
        "export A=1\n",
        "export A=\n",
        "# c\n",
        "  # c=1\n",
        "#A=3\n",
        "\n",
        "  \n",
        "A=\"multi\n",
        "line\"\n",
        "A='q\n",
        "q'\n",
        "A=`b\n",
        "c`\n",
        "A=\"x\" # c\n",
        "A=\"x\"y\n",
        "A=x #c #d\n",
        "A=x#c\n",
        "A: 1\n",
        "A = 1\n",
        "A=\"a\\\"b\"\n",
        "A='a\\'b'\n",
        "A=\"a\\nb\"\n",
        "A=a\\nb\n",
        "A=\"\\\\\"\n",
        "A=1 \n",
        "A=1",
        "A=\"1\"",
        "A= # c\n",
        "A=#c\n",
        "B=${A}${A}\n",
        "B=\"$A$A\"\n",
    ];
    let mut out = Vec::new();
    for a in L {
        for b in L {
            out.push(format!("{a}{b}"));
        }
    }
    out
}

/// SplitMix64: small, fast, and easy to reproduce in other languages.
pub struct Rng(pub u64);

impl Rng {
    pub fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }
    pub fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }
    pub fn chance(&mut self, percent: usize) -> bool {
        self.below(100) < percent
    }
    pub fn pick<'a>(&mut self, xs: &[&'a str]) -> &'a str {
        xs[self.below(xs.len())]
    }
}

const PIECES: [&str; 64] = [
    "a",
    "b",
    "z",
    "Q",
    "0",
    "7",
    "-",
    "_",
    ".",
    "/",
    ":",
    "@",
    "%",
    "+",
    "=",
    ",",
    ";",
    "!",
    "?",
    "*",
    "&",
    "|",
    "(",
    ")",
    "[",
    "]",
    "{",
    "}",
    "<",
    ">",
    "~",
    "^",
    " ",
    " ",
    "\t",
    "#",
    "#",
    "'",
    "\"",
    "`",
    "\\",
    "\\",
    "$",
    "$",
    "\u{e9}",
    "\u{fc}",
    "\u{6f22}",
    "\u{1f600}",
    "\u{a0}",
    "\u{3000}",
    "n",
    "t",
    "x",
    "$B",
    "${B}",
    "${C}",
    "${B:-d}",
    "${B-d}",
    "${B:+s}",
    "${B?e}",
    "$$",
    "\\$",
    "${b}",
    "${}",
];
const ESCAPES: [&str; 16] = [
    "\\n", "\\t", "\\r", "\\\\", "\\\"", "\\'", "\\$", "\\x", "\\ ", "\\0123", "\\a", "\\u0041", "\\#", "\\`", "\\b",
    "\\f",
];
const KEYS: [&str; 12] = ["A", "B", "C", "D", "E", "A", "B", "C", "a_1", "X.Y", "K-1", "_U"];

fn content(r: &mut Rng, allow_newline: bool) -> String {
    let mut s = String::new();
    for _ in 0..r.below(7) {
        if allow_newline && r.chance(4) {
            s.push('\n');
        } else if r.chance(15) {
            s.push_str(r.pick(&ESCAPES));
        } else {
            s.push_str(r.pick(&PIECES));
        }
    }
    s
}

fn value(r: &mut Rng) -> String {
    match r.below(10) {
        0 => String::new(),
        1..=3 => content(r, false),
        4 | 5 => format!("'{}'", content(r, true)),
        6 | 7 => format!("\"{}\"", content(r, true)),
        8 => format!("`{}`", content(r, true)),
        _ => {
            // shell-style concatenation and other mixtures
            let q = r.pick(&["'", "\"", "`", ""]);
            let q2 = r.pick(&["'", "\"", ""]);
            format!("{q}{}{q}{q2}{}{q2}", content(r, false), content(r, false))
        }
    }
}

fn line(r: &mut Rng) -> String {
    let mut s = String::new();
    match r.below(20) {
        0 => {}
        1 | 2 => {
            if r.chance(30) {
                s.push_str(r.pick(&[" ", "\t", "  "]));
            }
            s.push('#');
            s.push_str(&content(r, false));
        }
        _ => {
            if r.chance(5) {
                s.push_str(r.pick(&[" ", "\t"]));
            }
            if r.chance(10) {
                s.push_str(r.pick(&["export ", "export\t", "export  "]));
            }
            s.push_str(r.pick(&KEYS));
            if r.chance(3) {
                // bare key, no value
            } else {
                s.push_str(if r.chance(88) { "=" } else { r.pick(&[" = ", "= ", " =", ":", ": ", "==", "\t="]) });
                s.push_str(&value(r));
                if r.chance(20) {
                    s.push_str(r.pick(&[" # c", "#c", "  # c # d", " ", "\t", " #", "\t# c", " # it's \"q\""]));
                }
            }
        }
    }
    s
}

/// Random multi-line files from a grammar that mixes every construct above.
pub fn random(seed: u64, n: usize) -> Vec<String> {
    let mut r = Rng(seed);
    let mut out = Vec::with_capacity(n);
    for _ in 0..n {
        let mut f = String::new();
        if r.chance(1) {
            f.push('\u{feff}');
        }
        let lines = 1 + r.below(6);
        let crlf = r.chance(5);
        for i in 0..lines {
            f.push_str(&line(&mut r));
            if i + 1 < lines || r.chance(85) {
                f.push_str(if crlf { "\r\n" } else { "\n" });
            }
        }
        out.push(f);
    }
    out
}
