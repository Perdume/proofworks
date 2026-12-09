//! Files for the grammar tests: random sentences of the portable grammar, near misses made
//! by mutating them, and bounded exhaustive enumeration.

use super::corpus::Rng;
use dotenv_canon::grammar::{CLASSES, Class, Nt, Sym, rules};

/// One character of the class, chosen at random among characters that matter.
pub fn sample(class: Class, rng: &mut Rng) -> char {
    const OTHER_SPACE: &[char] =
        &['\u{a0}', '\u{1680}', '\u{2000}', '\u{2005}', '\u{200a}', '\u{202f}', '\u{205f}', '\u{3000}', '\u{feff}'];
    const CONTROL: &[char] = &[
        '\0', '\u{1}', '\u{7}', '\u{8}', '\u{b}', '\u{c}', '\u{e}', '\u{1b}', '\u{1c}', '\u{1f}', '\u{7f}', '\u{80}',
        '\u{85}', '\u{9f}',
    ];
    const OTHER: &[char] = &[
        '!',
        '%',
        '&',
        '(',
        ')',
        '*',
        '+',
        ',',
        '-',
        '/',
        ':',
        ';',
        '<',
        '>',
        '?',
        '@',
        '[',
        ']',
        '^',
        '{',
        '|',
        '}',
        '~',
        'é',
        'ß',
        '\u{17f}',
        '\u{212a}',
        'İ',
        '中',
        '😀',
        '\u{fffd}',
        '\u{300}',
        '\u{e000}',
        '\u{10ffff}',
        '\u{200b}',
        '\u{a1}',
        '\u{2027}',
        '\u{202a}',
    ];
    match class {
        Class::Lf => '\n',
        Class::Cr => '\r',
        Class::Sp => ' ',
        Class::Tab => '\t',
        Class::Hash => '#',
        Class::Eq => '=',
        Class::SQuote => '\'',
        Class::DQuote => '"',
        Class::Backslash => '\\',
        Class::Dollar => '$',
        Class::Backtick => '`',
        Class::Dot => '.',
        Class::Underscore => '_',
        Class::N => 'n',
        Class::Alpha => {
            let c = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmopqrstuvwxyz"[rng.below(51)];
            c as char
        }
        Class::Digit => (b'0' + rng.below(10) as u8) as char,
        Class::LineSep => ['\u{2028}', '\u{2029}'][rng.below(2)],
        Class::OtherSpace => OTHER_SPACE[rng.below(OTHER_SPACE.len())],
        Class::Control => CONTROL[rng.below(CONTROL.len())],
        Class::Other => OTHER[rng.below(OTHER.len())],
    }
}

fn pick_in(set: u32, rng: &mut Rng) -> char {
    let members: Vec<Class> = CLASSES.iter().copied().filter(|&c| set & (1 << c as u8) != 0).collect();
    // letters and "other" characters are most of real text
    let c = if rng.chance(40) && set & (1 << Class::Alpha as u8) != 0 {
        Class::Alpha
    } else {
        members[rng.below(members.len())]
    };
    sample(c, rng)
}

/// Does choosing this alternative keep a loop going?
fn continues(x: Nt, alt: usize) -> bool {
    matches!(
        (x, alt),
        (Nt::Rest, 0)
            | (Nt::Ctext, 1)
            | (Nt::WordTail, 1)
            | (Nt::B2, 0)
            | (Nt::B4, 0)
            | (Nt::Lead, 0)
            | (Nt::BareRest, 1)
            | (Nt::SqBody, 1)
            | (Nt::DqBody, 1)
    )
}

fn derive(x: Nt, out: &mut String, rng: &mut Rng, lines: &mut usize) {
    let alts = rules(x);
    if x == Nt::Binding && rng.chance(15) {
        out.push_str("export ");
    }
    if (x == Nt::SqBody || x == Nt::DqBody) && rng.chance(4) {
        out.push_str(["${A}", "${A:-b}", "${", "$A", "${A:x}", "${:-}"][rng.below(6)]);
    }
    let alt = if alts.len() == 1 {
        0
    } else {
        let loop_alt = (0..alts.len()).find(|&i| continues(x, i));
        match loop_alt {
            Some(l) => {
                let keep = match x {
                    Nt::Rest => {
                        *lines += 1;
                        *lines < 8 && rng.chance(75)
                    }
                    Nt::B2 | Nt::B4 | Nt::Lead => rng.chance(25),
                    _ => rng.chance(80),
                };
                if keep {
                    l
                } else {
                    // another alternative, at random
                    let others: Vec<usize> = (0..alts.len()).filter(|&i| i != l).collect();
                    others[rng.below(others.len())]
                }
            }
            None => rng.below(alts.len()),
        }
    };
    for s in &alts[alt] {
        match *s {
            Sym::T(set, _) => out.push(pick_in(set, rng)),
            Sym::N(y) => derive(y, out, rng, lines),
        }
    }
}

/// A random sentence of the context-free grammar (it may break a side condition).
pub fn sentence(rng: &mut Rng) -> String {
    let mut out = String::new();
    let mut lines = 0;
    derive(Nt::File, &mut out, rng, &mut lines);
    out
}

const TOKENS: &[&str] = &[
    "export ", "${A}", "${A:-b}", "$", "\\", "\\n", "'", "\"", "`", " #", "  #", "#", " ", "\t", "\r", "\n", "\r\n",
    "=", "\u{feff}", "\u{a0}", "\u{2028}", "\u{85}", "A", "A=", "\nA=1\n", "\u{0}", "\u{1c}",
];

/// A near miss: the text with one to three random edits.
pub fn mutate(text: &str, rng: &mut Rng) -> String {
    let mut cs: Vec<char> = text.chars().collect();
    for _ in 0..1 + rng.below(3) {
        let at = rng.below(cs.len() + 1);
        match rng.below(4) {
            0 if at < cs.len() => {
                cs.remove(at);
            }
            1 if at < cs.len() => cs[at] = sample(CLASSES[rng.below(CLASSES.len())], rng),
            2 => {
                let c = sample(CLASSES[rng.below(CLASSES.len())], rng);
                cs.insert(at, c);
            }
            _ => {
                let t = TOKENS[rng.below(TOKENS.len())];
                for (i, c) in t.chars().enumerate() {
                    cs.insert(at + i, c);
                }
            }
        }
    }
    cs.into_iter().collect()
}

/// Calls `f` on every concatenation of at most `max` tokens (with `prefix` and `suffix`).
pub fn exhaustive(tokens: &[&str], max: usize, prefix: &str, suffix: &str, mut f: impl FnMut(&str)) {
    let mut idx: Vec<usize> = Vec::new();
    let mut s = String::new();
    loop {
        s.clear();
        s.push_str(prefix);
        for &i in &idx {
            s.push_str(tokens[i]);
        }
        s.push_str(suffix);
        f(&s);
        // next tuple: odometer, growing the length when it wraps
        let mut k = idx.len();
        loop {
            if k == 0 {
                if idx.len() == max {
                    return;
                }
                idx.iter_mut().for_each(|d| *d = 0);
                idx.push(0);
                break;
            }
            k -= 1;
            idx[k] += 1;
            if idx[k] < tokens.len() {
                break;
            }
            idx[k] = 0;
        }
    }
}

/// How deep the exhaustive tests go: `DOTENV_CANON_DEPTH` adds to the default.
pub fn extra_depth() -> usize {
    std::env::var("DOTENV_CANON_DEPTH").ok().and_then(|v| v.parse().ok()).unwrap_or(0)
}
