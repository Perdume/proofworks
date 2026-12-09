//! Number shapes of 한글 numbering (번호 모양) and the `^n` format strings.

use alloc::string::String;

const HANGUL: [char; 14] = ['가', '나', '다', '라', '마', '바', '사', '아', '자', '차', '카', '타', '파', '하'];
const JAMO: [char; 14] = ['ㄱ', 'ㄴ', 'ㄷ', 'ㄹ', 'ㅁ', 'ㅂ', 'ㅅ', 'ㅇ', 'ㅈ', 'ㅊ', 'ㅋ', 'ㅌ', 'ㅍ', 'ㅎ'];
const GAN: [char; 10] = ['갑', '을', '병', '정', '무', '기', '경', '신', '임', '계'];
const GAN_HANJA: [char; 10] = ['甲', '乙', '丙', '丁', '戊', '己', '庚', '辛', '壬', '癸'];
const HANGUL_DIGITS: [&str; 10] = ["", "일", "이", "삼", "사", "오", "육", "칠", "팔", "구"];
const HANJA_DIGITS: [&str; 10] = ["", "一", "二", "三", "四", "五", "六", "七", "八", "九"];

fn push_decimal(out: &mut String, n: u32) {
    use core::fmt::Write;
    let _ = write!(out, "{n}");
}

fn roman(out: &mut String, mut n: u32, upper: bool) {
    if n == 0 || n >= 4000 {
        push_decimal(out, n);
        return;
    }
    const T: [(u32, &str); 13] = [
        (1000, "M"),
        (900, "CM"),
        (500, "D"),
        (400, "CD"),
        (100, "C"),
        (90, "XC"),
        (50, "L"),
        (40, "XL"),
        (10, "X"),
        (9, "IX"),
        (5, "V"),
        (4, "IV"),
        (1, "I"),
    ];
    for (v, s) in T {
        while n >= v {
            for c in s.chars() {
                out.push(if upper { c } else { c.to_ascii_lowercase() });
            }
            n -= v;
        }
    }
}

/// A, B, …, Z, AA, BB, … (한글 repeats the letter).
fn latin(out: &mut String, n: u32, base: u8) {
    if n == 0 {
        push_decimal(out, n);
        return;
    }
    let reps = (n - 1) / 26 + 1;
    let c = (base + ((n - 1) % 26) as u8) as char;
    for _ in 0..reps.min(16) {
        out.push(c);
    }
}

fn cycle(out: &mut String, n: u32, set: &[char]) {
    if n == 0 {
        push_decimal(out, n);
        return;
    }
    out.push(set[((n - 1) as usize) % set.len()]);
}

/// 1 → 일, 10 → 십, 23 → 이십삼, up to 9999; larger numbers in digits.
fn sino(out: &mut String, n: u32, digits: &[&str; 10], units: [&str; 4]) {
    if n == 0 || n > 9999 {
        push_decimal(out, n);
        return;
    }
    let ds = [n / 1000, (n / 100) % 10, (n / 10) % 10, n % 10];
    for (i, &d) in ds.iter().enumerate() {
        if d == 0 {
            continue;
        }
        if d != 1 || i == 3 {
            out.push_str(digits[d as usize]);
        }
        out.push_str(units[i]);
    }
}

fn circled(out: &mut String, n: u32, first: u32, len: u32) -> bool {
    if n >= 1 && n <= len {
        if let Some(c) = char::from_u32(first + n - 1) {
            out.push(c);
            return true;
        }
    }
    false
}

/// Write `n` in number shape `shape` (표 "번호 모양" of the format description).
pub fn format(out: &mut String, n: u32, shape: u8) {
    match shape {
        0 => push_decimal(out, n),
        1 => {
            // ①..⑳, ㉑..㉟, ㊱..㊿
            if !(circled(out, n, 0x2460, 20)
                || (n > 20 && circled(out, n - 20, 0x3251, 15))
                || (n > 35 && circled(out, n - 35, 0x32B1, 15)))
            {
                push_decimal(out, n);
            }
        }
        2 => roman(out, n, true),
        3 => roman(out, n, false),
        4 => latin(out, n, b'A'),
        5 => latin(out, n, b'a'),
        6 => {
            if !circled(out, n, 0x24B6, 26) {
                latin(out, n, b'A');
            }
        }
        7 => {
            if !circled(out, n, 0x24D0, 26) {
                latin(out, n, b'a');
            }
        }
        8 => cycle(out, n, &HANGUL),
        9 => {
            if !circled(out, n, 0x326E, 14) {
                cycle(out, n, &HANGUL);
            }
        }
        10 => cycle(out, n, &JAMO),
        11 => {
            if !circled(out, n, 0x3260, 14) {
                cycle(out, n, &JAMO);
            }
        }
        12 => sino(out, n, &HANGUL_DIGITS, ["천", "백", "십", ""]),
        13 => sino(out, n, &HANJA_DIGITS, ["千", "百", "十", ""]),
        14 => {
            if !circled(out, n, 0x3280, 10) {
                sino(out, n, &HANJA_DIGITS, ["千", "百", "十", ""]);
            }
        }
        15 => cycle(out, n, &GAN),
        16 => cycle(out, n, &GAN_HANJA),
        _ => push_decimal(out, n),
    }
}

/// Expand a numbering format: `^1`..`^7` become the counters of those levels
/// written in each level's shape. `counters[k]` and `shapes[k]` are level k+1.
pub fn expand(fmt: &str, counters: &[u32; 7], shapes: &[u8; 7]) -> String {
    let mut out = String::new();
    let mut it = fmt.chars().peekable();
    while let Some(c) = it.next() {
        if c == '^' {
            if let Some(&d) = it.peek() {
                if ('1'..='7').contains(&d) {
                    it.next();
                    let k = d as usize - '1' as usize;
                    format(&mut out, counters[k], shapes[k]);
                    continue;
                }
            }
        }
        out.push(c);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    fn f(n: u32, s: u8) -> String {
        let mut o = String::new();
        format(&mut o, n, s);
        o
    }
    #[test]
    fn shapes() {
        assert_eq!(f(3, 0), "3");
        assert_eq!(f(3, 1), "③");
        assert_eq!(f(21, 1), "㉑");
        assert_eq!(f(14, 2), "XIV");
        assert_eq!(f(14, 3), "xiv");
        assert_eq!(f(27, 4), "AA");
        assert_eq!(f(2, 8), "나");
        assert_eq!(f(2, 9), "㉯");
        assert_eq!(f(3, 10), "ㄷ");
        assert_eq!(f(23, 12), "이십삼");
        assert_eq!(f(10, 12), "십");
        assert_eq!(f(111, 13), "百十一");
        assert_eq!(f(1, 15), "갑");
        assert_eq!(expand("(^5)", &[1, 1, 1, 1, 4, 1, 1], &[0; 7]), "(4)");
        assert_eq!(expand("^1.^2", &[2, 3, 0, 0, 0, 0, 0], &[0, 8, 0, 0, 0, 0, 0]), "2.다");
    }
}
