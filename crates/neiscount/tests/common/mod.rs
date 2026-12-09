//! A small deterministic generator for the property tests (no dependencies).
#![allow(dead_code)]

pub struct Rng(u64);

impl Rng {
    pub fn new(seed: u64) -> Rng {
        Rng(seed ^ 0x9E37_79B9_7F4A_7C15)
    }
    pub fn next(&mut self) -> u64 {
        // splitmix64
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }
    pub fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }
    pub fn pick<'a, T>(&mut self, v: &'a [T]) -> &'a T {
        &v[self.below(v.len())]
    }
}

/// Pieces random record texts are made of: Hangul, rule terms and their look-alikes,
/// whitespace of every kind, punctuation, full-width letters, jamo, emoji.
pub const PIECES: &[&str] = &[
    "가",
    "나",
    "다",
    "함",
    "임",
    "음",
    ".",
    ",",
    " ",
    "  ",
    "\n",
    "\r\n",
    "\r",
    "\t",
    "\u{3000}",
    "\u{a0}",
    "\u{200b}",
    "·",
    "※",
    "…",
    "\"",
    "'",
    "(",
    ")",
    "3.5",
    "1등급",
    "토익",
    "TOEIC",
    "toeic",
    "ＴＯＥＩＣ",
    "대회",
    "교내",
    "전국",
    "서울대",
    "서울대공원",
    "대학교",
    "고등학교",
    "한빛",
    "여고",
    "의사",
    "아버지",
    "교수",
    "의 ",
    "특강",
    "논문",
    "학회",
    "투고",
    "발표",
    "책",
    "출간",
    "특허",
    "출원",
    "미국",
    "봉사",
    "장학",
    "장학사",
    "학원",
    "대학원",
    "삼성",
    "애플리케이션",
    "수상",
    "수상한",
    "자격증",
    "모의고사",
    "학평",
    "\u{1100}\u{1161}",
    "\u{11a8}",
    "ㄱ",
    "😀",
    "👨\u{200d}👩\u{200d}👧",
    "é",
    "學",
    "Ａ",
    "^",
    "$",
    "\\",
];

pub fn text(rng: &mut Rng, max_pieces: usize) -> String {
    let n = rng.below(max_pieces + 1);
    let mut s = String::new();
    for _ in 0..n {
        s.push_str(rng.pick(PIECES));
    }
    s
}
