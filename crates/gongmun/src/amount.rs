//! 금액: `금113,560원(금일십일만삼천오백육십원)` (시행규칙 제2조제2항).

use alloc::format;
use alloc::string::String;

use crate::Ctx;
use crate::text::{commas, is_hangul, next_char, prev_char};

const DIGIT: [&str; 10] = ["영", "일", "이", "삼", "사", "오", "육", "칠", "팔", "구"];
const SMALL: [&str; 4] = ["", "십", "백", "천"];
const BIG: [&str; 5] = ["", "만", "억", "조", "경"];

/// The Korean reading of an amount as public documents write it: every digit
/// spelled, `일` kept before 십·백·천·만·억·조·경 (`10` → `일십`), no spaces,
/// `0` → `영`. The same convention as `hangulkit::gongmun_words`.
///
/// ```
/// assert_eq!(gongmun::amount_hangul(113_560), "일십일만삼천오백육십");
/// assert_eq!(gongmun::amount_hangul(100_010_000), "일억일만");
/// assert_eq!(gongmun::amount_hangul(0), "영");
/// ```
pub fn amount_hangul(n: u64) -> String {
    if n == 0 {
        return String::from(DIGIT[0]);
    }
    let mut groups = [0u64; 5];
    let mut m = n;
    for g in groups.iter_mut() {
        *g = m % 10_000;
        m /= 10_000;
    }
    let mut s = String::new();
    for gi in (0..5).rev() {
        let g = groups[gi];
        if g == 0 {
            continue;
        }
        let ds = [g / 1000, g / 100 % 10, g / 10 % 10, g % 10];
        for (k, &d) in ds.iter().enumerate() {
            if d != 0 {
                s.push_str(DIGIT[d as usize]);
                s.push_str(SMALL[3 - k]);
            }
        }
        s.push_str(BIG[gi]);
    }
    s
}

/// `금113,560원(금일십일만삼천오백육십원)`.
pub fn amount_text(n: u64) -> String {
    format!("금{}원(금{}원)", commas(n), amount_hangul(n))
}

/// Reads a Korean amount leniently: spaces ignored, `일` before a unit optional
/// (`십만` = `일십만`), `금` and `원` around it optional, `영` for zero.
pub fn parse_hangul_amount(s: &str) -> Option<u128> {
    let mut core = s.trim();
    core = core.strip_prefix('금').unwrap_or(core).trim_start();
    core = core.strip_suffix('정').unwrap_or(core).trim_end();
    core = core.strip_suffix('원').unwrap_or(core).trim_end();
    if core.is_empty() {
        return None;
    }
    let mut total: u128 = 0;
    let mut section: u128 = 0;
    let mut digit: Option<u128> = None;
    let mut last_big = u32::MAX;
    let mut saw = false;
    for c in core.chars() {
        if c == ' ' {
            continue;
        }
        let d = match c {
            '영' | '공' => Some(0),
            '일' => Some(1),
            '이' => Some(2),
            '삼' => Some(3),
            '사' => Some(4),
            '오' => Some(5),
            '육' | '륙' => Some(6),
            '칠' => Some(7),
            '팔' => Some(8),
            '구' => Some(9),
            _ => None,
        };
        if let Some(d) = d {
            if digit.is_some() {
                return None;
            }
            digit = Some(d);
            saw = true;
            continue;
        }
        let small = match c {
            '십' => Some(10u128),
            '백' => Some(100),
            '천' => Some(1000),
            _ => None,
        };
        if let Some(u) = small {
            // units must fall: 천 > 백 > 십 inside one section
            let v = digit.unwrap_or(1) * u;
            if section % (u * 10) != 0 {
                return None;
            }
            section += v;
            digit = None;
            saw = true;
            continue;
        }
        let big = match c {
            '만' => Some(1u32),
            '억' => Some(2),
            '조' => Some(3),
            '경' => Some(4),
            _ => None,
        };
        if let Some(b) = big {
            if b >= last_big {
                return None;
            }
            last_big = b;
            let sec = section + digit.unwrap_or(0);
            let sec = if sec == 0 { 1 } else { sec };
            total = total.checked_add(sec.checked_mul(10u128.pow(4 * b))?)?;
            section = 0;
            digit = None;
            saw = true;
            continue;
        }
        return None;
    }
    if !saw {
        return None;
    }
    total.checked_add(section + digit.unwrap_or(0))
}

/// Hangul that may follow `원` in an amount (particles and endings), so that
/// `3원칙` or `5원장` are not amounts.
fn after_won_ok(c: Option<char>) -> bool {
    match c {
        None => true,
        Some(c) if !is_hangul(c) => true,
        Some(c) => matches!(
            c,
            '은' | '는'
                | '이'
                | '가'
                | '을'
                | '를'
                | '의'
                | '에'
                | '으'
                | '과'
                | '와'
                | '도'
                | '만'
                | '씩'
                | '까'
                | '부'
                | '짜'
                | '정'
                | '내'
                | '미'
                | '초'
                | '상'
                | '어'
                | '로'
                | '및'
                | '인'
                | '입'
                | '임'
                | '일'
                | '대'
                | '선'
                | '꼴'
                | '권'
                | '보'
                | '뿐'
                | '조'
                | '마'
                | '쯤'
        ),
    }
}

pub(crate) fn scan(cx: &mut Ctx) {
    let t = cx.t;
    let b = t.as_bytes();
    let mut i = 0;
    while i < b.len() {
        if !b[i].is_ascii_digit() {
            i += 1;
            continue;
        }
        let pc = prev_char(t, i);
        let left_ok = match pc {
            None => true,
            Some(c) => {
                !(c.is_ascii_alphanumeric()
                    || matches!(c, ',' | '.' | '-' | '+' | '_' | '/' | ':' | '~'))
            }
        };
        // digit run with commas between digits
        let mut j = i;
        while j < b.len()
            && (b[j].is_ascii_digit()
                || (b[j] == b',' && j + 1 < b.len() && b[j + 1].is_ascii_digit()))
        {
            j += 1;
        }
        if !left_ok || (j < b.len() && b[j] == b'.' && j + 1 < b.len() && b[j + 1].is_ascii_digit())
        {
            i = j.max(i + 1);
            continue;
        }
        let raw = &t[i..j];
        let digits: String = raw.chars().filter(|c| c.is_ascii_digit()).collect();
        let value: Option<u64> = if digits.len() <= 19 {
            digits.parse().ok()
        } else {
            None
        };
        let Some(value) = value else {
            i = j;
            continue;
        };
        let mut k = j;
        if k < b.len() && b[k] == b' ' {
            k += 1;
        }
        if t[k..].starts_with("천원") || t[k..].starts_with("천 원") {
            let unit_end = k + if t[k..].starts_with("천원") {
                "천원".len()
            } else {
                "천 원".len()
            };
            if value > 0 && after_won_ok(next_char(t, unit_end)) {
                thousand(cx, i, unit_end, value);
            }
            i = unit_end;
            continue;
        }
        if !t[k..].starts_with('원') {
            i = j;
            continue;
        }
        let won_end = k + '원'.len_utf8();
        if !after_won_ok(next_char(t, won_end)) || t[won_end..].starts_with("칙") {
            i = won_end;
            continue;
        }
        // prefix: 금 / 금␠ / 총
        let mut start = i;
        let mut geum = false;
        let mut geum_space = false;
        let before = &t[..i];
        if before.ends_with('금') && !prev_char(before, i - 3).is_some_and(is_hangul) {
            geum = true;
            start = i - '금'.len_utf8();
        } else if before.ends_with("금 ") && !prev_char(before, i - 4).is_some_and(is_hangul) {
            geum = true;
            geum_space = true;
            start = i - "금 ".len();
        }
        let total = !geum && (before.ends_with("총 ") || before.ends_with('총'));
        let commas_ok = raw == commas(value);
        let words = amount_hangul(value);
        // existing reading in brackets
        let mut p = won_end;
        let mut gap = 0;
        while let Some(c) = next_char(t, p) {
            if c == ' ' && gap < 2 {
                p += 1;
                gap += 1;
            } else {
                break;
            }
        }
        let mut paren: Option<(usize, usize, &str)> = None;
        if t[p..].starts_with('(') {
            let inner_start = p + 1;
            let lim = (inner_start + 160).min(t.len());
            let mut q = inner_start;
            while q < lim {
                let c = next_char(t, q).unwrap_or('\n');
                if c == ')' || c == '\n' || c == '(' {
                    break;
                }
                q += c.len_utf8();
            }
            if q < t.len() && t[q..].starts_with(')') {
                let inner = &t[inner_start..q];
                if inner.trim_start().starts_with('금') || parse_hangul_amount(inner).is_some() {
                    paren = Some((p, q + 1, inner));
                }
            }
        }
        let canon_paren = format!("(금{words}원)");
        let lead = if geum {
            "금"
        } else if total {
            ""
        } else {
            "금"
        };
        match paren {
            Some((ps, pe, inner)) => {
                let read = parse_hangul_amount(inner);
                let prefix = if geum { "금" } else { "" };
                let fixed = format!("{prefix}{}원{canon_paren}", commas(value));
                if read != Some(u128::from(value)) {
                    let shown = match read {
                        Some(r) => format!(
                            "괄호 안 한글 금액은 {r}원으로 읽혀 숫자 {}원과 다릅니다.",
                            commas(value)
                        ),
                        None => String::from("괄호 안 한글 금액을 읽을 수 없습니다."),
                    };
                    cx.push(
                        start..pe,
                        "amount-mismatch",
                        format!("{shown} 숫자가 맞다면 ‘{fixed}’로 고칩니다."),
                        Some(fixed),
                    );
                } else if inner != &canon_paren[1..canon_paren.len() - 1]
                    || !commas_ok
                    || geum_space
                    || ps != won_end
                {
                    cx.push(
                        start..pe,
                        "amount",
                        format!("금액은 ‘{fixed}’처럼 숫자에 쉼표를 찍고 바로 뒤 괄호 안에 ‘금…원’을 붙여 씁니다."),
                        Some(fixed),
                    );
                }
                i = pe;
            }
            None => {
                let fixed = format!("{lead}{}원{canon_paren}", commas(value));
                cx.push(
                    start..won_end,
                    "amount",
                    format!("금액은 숫자 다음 괄호 안에 한글로도 적습니다: ‘{fixed}’."),
                    Some(fixed),
                );
                i = won_end;
            }
        }
    }
}

/// `21,345천원` → `2,134만 5천 원` (만 단위로 읽기 쉽게).
fn thousand(cx: &mut Ctx, start: usize, end: usize, value: u64) {
    let Some(v) = value.checked_mul(1000) else {
        return;
    };
    let eok = v / 100_000_000;
    let man = v / 10_000 % 10_000;
    let cheon = v % 10_000 / 1000;
    let mut parts: alloc::vec::Vec<String> = alloc::vec::Vec::new();
    if eok > 0 {
        parts.push(format!("{}억", commas(eok)));
    }
    if man > 0 {
        parts.push(format!("{}만", commas(man)));
    }
    if cheon > 0 {
        parts.push(format!("{cheon}천"));
    }
    let fixed = format!("{} 원", parts.join(" "));
    cx.push(
        start..end,
        "amount-thousand",
        format!("‘천 원’ 단위는 읽기 어려우므로 만 단위로 씁니다: ‘{fixed}’."),
        Some(fixed),
    );
}
