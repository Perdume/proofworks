//! Adversarial tables for the ooxml gate (shared by tests and examples/adversarial.rs).
#![allow(dead_code)]

pub struct Rng(pub u64);
impl Rng {
    pub fn next(&mut self) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545F4914F6CDD1D)
    }
    pub fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }
}

/// A cell of a generated table: text or a canonical number.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum GenCell {
    Empty,
    Text(String),
    Number(String),
}

const PIECES: &[&str] = &[
    "김민준",
    "서울특별시 강남구",
    "010-1234-5678",
    "01012345678",
    "00123",
    "1-2",
    "3/4",
    "1E5",
    "50%",
    "(123)",
    "=1+1",
    "+82",
    "-빠른배송",
    "@문의",
    "_x000D_",
    "_x005F_",
    "_xABCD_",
    "_x00e9_",
    "_x",
    "x_",
    "a&b",
    "<tag>",
    "\"q\"",
    "'",
    " ",
    "  lead",
    "trail  ",
    "\t",
    "\n",
    "\r\n",
    "\r",
    "😀",
    "👨‍👩‍👧",
    "✔︎",
    "—",
    "•",
    "⑳",
    "é",
    "\u{1112}\u{1161}\u{11AB}",
    "\u{0}",
    "\u{1}",
    "\u{8}",
    "\u{B}",
    "\u{C}",
    "\u{1F}",
    "\u{7F}",
    "\u{FFFE}",
    "\u{FFFF}",
    "\u{FEFF}",
    "\u{200B}",
    "\u{10FFFF}",
    "]]>",
    "&#13;",
    "&amp;",
    "TRUE",
    "false",
    "#N/A",
    "0",
    "-0",
    "1.50",
    "4123456789012345",
    "123456789012",
    "0.000001",
    "١٢٣",
];

pub fn text(rng: &mut Rng) -> String {
    let mut s = String::new();
    for _ in 0..rng.below(4) + 1 {
        s.push_str(PIECES[rng.below(PIECES.len())]);
    }
    s
}

pub fn number(rng: &mut Rng) -> String {
    let neg = rng.below(4) == 0;
    let int_digits = rng.below(16);
    let frac_digits = if int_digits >= 15 { 0 } else { rng.below(16 - int_digits) };
    let mut s = String::new();
    if int_digits == 0 {
        s.push('0');
    } else {
        s.push((b'1' + rng.below(9) as u8) as char);
        for _ in 1..int_digits {
            s.push((b'0' + rng.below(10) as u8) as char);
        }
    }
    if frac_digits > 0 {
        s.push('.');
        for _ in 1..frac_digits {
            s.push((b'0' + rng.below(10) as u8) as char);
        }
        s.push((b'1' + rng.below(9) as u8) as char);
    }
    if neg && s != "0" {
        s.insert(0, '-');
    }
    s
}

/// A random table: 0..=rows rows of 0..=cols cells.
pub fn table(rng: &mut Rng, rows: usize, cols: usize) -> Vec<Vec<GenCell>> {
    let nrows = rng.below(rows + 1);
    let ncols = rng.below(cols) + 1;
    (0..nrows)
        .map(|_| {
            let n = if rng.below(8) == 0 { rng.below(ncols + 1) } else { ncols };
            (0..n)
                .map(|_| match rng.below(10) {
                    0 => GenCell::Empty,
                    1..=3 => GenCell::Number(number(rng)),
                    _ => GenCell::Text(text(rng)),
                })
                .collect()
        })
        .collect()
}

pub fn values(row: &[GenCell]) -> Vec<ooxml::Value<'_>> {
    row.iter()
        .map(|c| match c {
            GenCell::Empty => ooxml::Value::Empty,
            GenCell::Text(t) => ooxml::Value::Text(t),
            GenCell::Number(n) => ooxml::Value::Number(n),
        })
        .collect()
}
