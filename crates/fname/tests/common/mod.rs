//! Random names and rules shared by the property tests.
#![allow(dead_code)]

use fname::{At, Case, DateFrom, DateTime, FileIn, Meta, Part, Person, Roster, Rule, Rules, SortBy};

/// xorshift64*: small, fast and reproducible.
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
    pub fn below(&mut self, n: usize) -> usize {
        (self.next() % n.max(1) as u64) as usize
    }
    pub fn chance(&mut self, percent: u64) -> bool {
        self.next() % 100 < percent
    }
    pub fn pick<'a, T>(&mut self, xs: &'a [T]) -> &'a T {
        &xs[self.below(xs.len())]
    }
}

const SURNAMES: &[&str] = &["김", "이", "박", "최", "정", "강", "조", "윤", "장", "임"];
const GIVEN: &[&str] = &["민", "민수", "서연", "지호", "하은", "도윤", "서준", "수", "철수", "영희", "지우", "예린"];
const WORDS: &[&str] = &[
    "보고서",
    "최종",
    "과제",
    "독후감",
    "사진",
    "IMG_",
    "KakaoTalk_",
    "scan",
    "Report",
    "final",
    "수정본",
    "제출",
    "1학년",
    "2반",
    "회의록",
];
const MARKS: &[&str] = &[" - 복사본", " (1)", "(2)", " 복사본 2", " - Copy (3)", " copy", "의 사본", "[1]", "Copy of "];
const RESERVED: &[&str] =
    &["CON", "con", "PRN", "AUX", "NUL", "nul ", "COM1", "COM¹", "LPT3", "LPT²", "COM0", "CONIN$"];
const ODDS: &[&str] = &["~$", "_vti_", ".lock", "desktop.ini", "forms", ".", "..", " ", "  ", "...", "\u{3000}"];
const EXTS: &[&str] =
    &[".hwp", ".HWP", ".jpg", ".JPG", ".jpeg", ".txt", ".tar.gz", ".pdf", ".hwpx", "", "", ".001", ".", ". "];
const EMOJI: &[&str] = &["😀", "👍🏽", "👨‍👩‍👧", "❤️", "🇰🇷", "🧑🏻‍💻", "✈"];
const COMBINING: &[char] = &['\u{301}', '\u{308}', '\u{323}', '\u{302}', '\u{20DD}', '\u{1AB0}'];
const FORBIDDEN: &[char] = &['<', '>', ':', '"', '/', '\\', '|', '?', '*', '\u{1}', '\u{1f}', '\0', '\t'];

fn syllable(r: &mut Rng) -> char {
    char::from_u32(0xAC00 + r.below(11172) as u32).unwrap()
}

/// One random name: Hangul (sometimes decomposed), emoji, combining marks, forbidden and
/// control characters, device names, copy marks, odd extensions, sometimes very long.
pub fn name(r: &mut Rng) -> String {
    let mut s = String::new();
    let parts = 1 + r.below(5);
    for _ in 0..parts {
        match r.below(14) {
            0 | 1 => {
                s.push_str(r.pick(SURNAMES));
                s.push_str(r.pick(GIVEN));
            }
            2 | 3 => s.push_str(r.pick(WORDS)),
            4 => s.push_str(&format!("{}", r.below(100_000))),
            5 => s.push_str(r.pick(MARKS)),
            6 => s.push_str(r.pick(RESERVED)),
            7 => s.push_str(r.pick(ODDS)),
            8 => s.push_str(r.pick(EMOJI)),
            9 => {
                let base = *r.pick(&['a', 'e', 'o', 'A', 'u']);
                s.push(base);
                for _ in 0..1 + r.below(3) {
                    s.push(*r.pick(COMBINING));
                }
            }
            10 => s.push(*r.pick(FORBIDDEN)),
            11 => {
                for _ in 0..1 + r.below(4) {
                    s.push(syllable(r));
                }
            }
            12 => s.push(*r.pick(&[' ', '_', '-', '.', '(', ')', '\u{a0}', '\u{200b}'])),
            _ => {
                // Very long: 80 to 300 characters.
                let n = 80 + r.below(220);
                for _ in 0..n {
                    if r.chance(50) {
                        s.push(syllable(r));
                    } else {
                        s.push((b'a' + r.below(26) as u8) as char);
                    }
                }
            }
        }
        if r.chance(30) {
            s.push(*r.pick(&[' ', '_', '-']));
        }
    }
    s.push_str(r.pick(EXTS));
    if r.chance(25) {
        s = fname::nfd(&s);
    }
    if r.chance(5) {
        s = s.to_uppercase();
    }
    s
}

pub fn date(r: &mut Rng) -> Option<DateTime> {
    if r.chance(20) {
        return None;
    }
    DateTime::parse(&format!(
        "{:04}-{:02}-{:02} {:02}:{:02}:{:02}",
        2000 + r.below(30),
        1 + r.below(12),
        1 + r.below(28),
        r.below(24),
        r.below(60),
        r.below(60)
    ))
}

/// A batch of distinct names; some pairs differ only in case or normalization.
pub fn batch(r: &mut Rng, n: usize) -> Vec<FileIn> {
    let mut seen = std::collections::BTreeSet::new();
    let mut out = Vec::new();
    while out.len() < n {
        let mut nm = name(r);
        if !out.is_empty() && r.chance(3) {
            let other: &FileIn = &out[r.below(out.len())];
            nm = match r.below(3) {
                0 => other.name.to_lowercase(),
                1 => fname::nfd(&other.name),
                _ => fname::nfc(&other.name),
            };
        }
        if seen.insert(nm.clone()) {
            out.push(FileIn { name: nm, meta: Meta { taken: date(r), modified: date(r) } });
        }
    }
    out
}

pub fn roster(r: &mut Rng) -> Roster {
    let mut people = Vec::new();
    for i in 0..3 + r.below(10) {
        let mut p = Person::new(&format!("10{:03}", 200 + i), &format!("{}{}", r.pick(SURNAMES), r.pick(GIVEN)));
        if r.chance(20) {
            p.aliases.push(String::from(*r.pick(&["Minsu", "Jiho", "예린이"])));
        }
        p.fields.push((String::from("반"), format!("{}", 1 + r.below(9))));
        people.push(p);
    }
    Roster { people }
}

/// 1 to 4 random rule lines; `Map` rules permute some of `files` to make chains and cycles.
pub fn rules(r: &mut Rng, files: &[FileIn], allow_input_sort: bool) -> Rules {
    let mut rules = Rules::default();
    let ats = [At::Prefix, At::Suffix, At::Replace];
    // Sometimes only a mapping, so its chains and cycles survive to the step order.
    let pure_map = r.chance(15);
    for _ in 0..if pure_map { 1 } else { 1 + r.below(4) } {
        let rule = match if pure_map { 12 } else { r.below(13) } {
            0 => {
                let find = String::from(*r.pick(&["IMG_*", "보고서", "?", "*", "(*)", "최종", "a", " ", "*.", "_"]));
                Rule::Replace {
                    find,
                    with: String::from(*r.pick(&["", "_", "사진", ":", "x", " ", "CON"])),
                    wildcard: r.chance(60),
                    ignore_case: r.chance(50),
                    first_only: r.chance(30),
                    part: *r.pick(&[Part::Stem, Part::Stem, Part::Ext, Part::Name]),
                }
            }
            1 => Rule::Insert {
                text: String::from(*r.pick(&["2026_", "_최종", "NUL", "", ".", "a/b", " "])),
                at: *r.pick(&ats),
            },
            2 => Rule::Number {
                start: r.below(3) as u64,
                step: 1 + r.below(2) as u64,
                width: r.below(4),
                at: *r.pick(&ats),
                sep: String::from(*r.pick(&["_", "-", "", " "])),
                sort: if allow_input_sort {
                    *r.pick(&[SortBy::Name, SortBy::Taken, SortBy::Modified, SortBy::Input])
                } else {
                    *r.pick(&[SortBy::Name, SortBy::Taken, SortBy::Modified])
                },
                descending: r.chance(30),
            },
            3 => Rule::Date {
                from: *r.pick(&[DateFrom::Taken, DateFrom::Modified, DateFrom::TakenOrModified]),
                format: String::from(*r.pick(&["YYYY-MM-DD", "YYMMDD_hhmmss", "YYYY:MM:DD"])),
                at: *r.pick(&ats),
                sep: String::from("_"),
            },
            4 => Rule::ExtCase(*r.pick(&[Case::Lower, Case::Upper])),
            5 => Rule::Spaces { to: String::from(*r.pick(&["_", "", " ", "-"])) },
            6 => Rule::Underscores { to: String::from(*r.pick(&[" ", "", "."])) },
            7 | 8 => Rule::StripCopy,
            9 => Rule::Trim { collapse: r.chance(50) },
            10 => {
                rules.vars.push((String::from("과제"), String::from(*r.pick(&["독후감", "보고서", ""]))));
                if r.chance(50) {
                    rules.roster = Some(roster(r));
                    Rule::Template {
                        pattern: String::from(*r.pick(&["{학번}_{이름}_{과제}", "{반}반_{이름}", "{이름}"])),
                    }
                } else {
                    Rule::Template {
                        pattern: String::from(*r.pick(&["{과제}_{번호}", "{원래이름}_{날짜}", "{현재이름}"])),
                    }
                }
            }
            _ => {
                // Permute a random subset: chains, swaps and longer cycles.
                let mut idx: Vec<usize> = (0..files.len()).filter(|_| r.chance(50)).collect();
                let mut perm = idx.clone();
                for i in (1..perm.len()).rev() {
                    let j = r.below(i + 1);
                    perm.swap(i, j);
                }
                let mut pairs: Vec<(String, String)> =
                    idx.iter().zip(&perm).map(|(&a, &b)| (files[a].name.clone(), files[b].name.clone())).collect();
                if r.chance(30) && !idx.is_empty() {
                    let a = idx.pop().unwrap();
                    pairs.push((files[a].name.clone(), name(r)));
                }
                Rule::Map { pairs }
            }
        };
        rules.rules.push(rule);
    }
    rules.nfc = r.chance(85);
    rules.via_temp = r.chance(90);
    if r.chance(20) {
        rules.replacement = *r.pick(&['_', '-', ':', '\u{ff3f}']);
    }
    if r.chance(30) {
        for _ in 0..1 + r.below(4) {
            rules.existing.push(if r.chance(50) && !files.is_empty() {
                // A name some file may want.
                let f = &files[r.below(files.len())].name;
                let (s, e) = fname::split_ext(f);
                format!("{}_2{}", fname::nfc(s), e)
            } else {
                name(r)
            });
        }
    }
    if r.chance(10) {
        rules.dir = Some(String::from("C:\\Users\\선생님\\Desktop\\2026학년도 1학기 수행평가 제출물"));
    }
    rules
}
