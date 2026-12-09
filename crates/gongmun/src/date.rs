//! 날짜: `2026. 12. 9.(수)` (규정 제7조제5항, 2025 편람 49쪽·44쪽).

use alloc::format;
use alloc::string::String;

use crate::Ctx;
use crate::text::{digits_at, is_hspace, next_char, num, prev_char, skip_hspace, skip_spaces};

const WD: [char; 7] = ['일', '월', '화', '수', '목', '금', '토'];
const WD_LONG: [&str; 7] = [
    "일요일",
    "월요일",
    "화요일",
    "수요일",
    "목요일",
    "금요일",
    "토요일",
];

/// Day of the week, 0 = 일요일 … 6 = 토요일 (proleptic Gregorian).
pub fn weekday(y: i64, m: u32, d: u32) -> usize {
    const T: [i64; 12] = [0, 3, 2, 5, 0, 3, 5, 1, 4, 6, 2, 4];
    let y = if m < 3 { y - 1 } else { y };
    (y + y.div_euclid(4) - y.div_euclid(100)
        + y.div_euclid(400)
        + T[(m - 1) as usize]
        + i64::from(d))
    .rem_euclid(7) as usize
}

pub(crate) fn days_in_month(y: i64, m: u32) -> u32 {
    match m {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if (y % 4 == 0 && y % 100 != 0) || y % 400 == 0 => 29,
        2 => 28,
        _ => 0,
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Style {
    Dot,
    Dash,
    Slash,
}

struct Parsed {
    start: usize,
    core_end: usize,
    y: i64,
    m: u32,
    d: u32,
}

struct Weekday {
    paren_start: usize,
    inner_start: usize,
    inner_end: usize,
    paren_end: usize,
    idx: usize,
}

fn apostrophe(c: char) -> bool {
    matches!(c, '\'' | '’' | '‘')
}

fn left_ok(t: &str, i: usize) -> bool {
    match prev_char(t, i) {
        None => true,
        Some(c) => {
            !(c.is_ascii_alphanumeric()
                || matches!(c, '.' | '-' | '/' | '_' | ':' | ',' | '\'' | '’'))
        }
    }
}

/// `2026.12.9`, `2026. 12. 09.`, `2026-12-09`, `2026/12/09`, `’26. 1. 5.`
fn parse_numeric(t: &str, i: usize) -> Option<(Parsed, String)> {
    let b = t.as_bytes();
    let (year_text, y, mut j) = {
        let c = next_char(t, i)?;
        if apostrophe(c) {
            let a = i + c.len_utf8();
            if digits_at(b, a) != 2 {
                return None;
            }
            (
                format!("{c}{}", &t[a..a + 2]),
                2000 + num(b, a, 2) as i64,
                a + 2,
            )
        } else {
            if digits_at(b, i) != 4 {
                return None;
            }
            let y = num(b, i, 4) as i64;
            if y < 1000 {
                return None;
            }
            (String::from(&t[i..i + 4]), y, i + 4)
        }
    };
    let k = skip_spaces(b, j, 1);
    let style = match b.get(k) {
        Some(b'.') => Style::Dot,
        Some(b'-') if k == j => Style::Dash,
        Some(b'/') if k == j => Style::Slash,
        _ => return None,
    };
    let sep = b[k];
    j = k + 1;
    if style == Style::Dot {
        j = skip_spaces(b, j, 2);
    }
    let mn = digits_at(b, j);
    if mn == 0 || mn > 2 {
        return None;
    }
    let m = num(b, j, mn) as u32;
    j += mn;
    let k = if style == Style::Dot {
        skip_spaces(b, j, 1)
    } else {
        j
    };
    let month_end = j;
    // year and month only: `’26. 1` / `2026. 1.` (written `’26. 1.`, 2025 편람 44쪽 9))
    let second_sep = b.get(k) == Some(&sep)
        && (style != Style::Dot || {
            let d0 = skip_spaces(b, k + 1, 2);
            b.get(d0).is_some_and(u8::is_ascii_digit)
        });
    if !second_sep {
        if style != Style::Dot || !(1..=12).contains(&m) {
            return None;
        }
        let spaced = t[i..].contains(". ")
            && b.get(i + year_text.len()) == Some(&b'.')
            && b.get(i + year_text.len() + 1) == Some(&b' ');
        if !(apostrophe(next_char(t, i)?) || spaced) {
            return None;
        }
        let mut end = month_end;
        if b.get(k) == Some(&b'.') {
            end = k + 1;
        } else if next_char(t, month_end).is_some_and(|c| c.is_alphanumeric() || c == '.') {
            return None;
        }
        return Some((
            Parsed {
                start: i,
                core_end: end,
                y,
                m,
                d: 0,
            },
            year_text,
        ));
    }
    j = k + 1;
    if style == Style::Dot {
        j = skip_spaces(b, j, 2);
    }
    let dn = digits_at(b, j);
    if dn == 0 || dn > 2 {
        return None;
    }
    let d = num(b, j, dn) as u32;
    j += dn;
    let mut core_end = j;
    if style == Style::Dot {
        let k = skip_spaces(b, j, 1);
        if b.get(k) == Some(&b'.') {
            if b.get(k + 1).is_some_and(u8::is_ascii_digit) {
                return None;
            }
            core_end = k + 1;
        }
    } else if let Some(c) = next_char(t, j) {
        if c.is_ascii_alphanumeric() || matches!(c, '-' | '/' | '_' | '.') {
            return None;
        }
    }
    if !(1..=12).contains(&m) || d == 0 || d > days_in_month(y, m) {
        return None;
    }
    Some((
        Parsed {
            start: i,
            core_end,
            y,
            m,
            d,
        },
        year_text,
    ))
}

/// `2026년 12월 9일`
fn parse_korean(t: &str, i: usize) -> Option<(Parsed, String)> {
    let b = t.as_bytes();
    if digits_at(b, i) != 4 {
        return None;
    }
    let y = num(b, i, 4) as i64;
    if y < 1000 {
        return None;
    }
    let mut j = skip_spaces(b, i + 4, 1);
    j = t[j..].starts_with('년').then(|| j + '년'.len_utf8())?;
    let (m, d, end) = parse_md_korean_tail(t, skip_spaces(b, j, 1))?;
    if d > days_in_month(y, m) {
        return None;
    }
    Some((
        Parsed {
            start: i,
            core_end: end,
            y,
            m,
            d,
        },
        String::from(&t[i..i + 4]),
    ))
}

/// `12월 9일` from `j`; returns month, day and the end.
fn parse_md_korean_tail(t: &str, j: usize) -> Option<(u32, u32, usize)> {
    let b = t.as_bytes();
    let mn = digits_at(b, j);
    if mn == 0 || mn > 2 {
        return None;
    }
    let m = num(b, j, mn) as u32;
    let mut k = skip_spaces(b, j + mn, 1);
    k = t[k..].starts_with('월').then(|| k + '월'.len_utf8())?;
    k = skip_spaces(b, k, 1);
    let dn = digits_at(b, k);
    if dn == 0 || dn > 2 {
        return None;
    }
    let d = num(b, k, dn) as u32;
    let mut e = skip_spaces(b, k + dn, 1);
    e = t[e..].starts_with('일').then(|| e + '일'.len_utf8())?;
    if matches!(next_char(t, e), Some('간' | '째' | '차' | '요')) {
        return None;
    }
    if !(1..=12).contains(&m) || d == 0 || d > 31 {
        return None;
    }
    Some((m, d, e))
}

/// `M. D.` / `M.D` after a range mark.
fn parse_partial(t: &str, j: usize) -> Option<(u32, u32, usize)> {
    let b = t.as_bytes();
    if let Some(r) = parse_md_korean_tail(t, j) {
        return Some(r);
    }
    let mn = digits_at(b, j);
    if mn == 0 || mn > 2 {
        return None;
    }
    let m = num(b, j, mn) as u32;
    let mut k = skip_spaces(b, j + mn, 1);
    if b.get(k) != Some(&b'.') {
        return None;
    }
    k = skip_spaces(b, k + 1, 2);
    let dn = digits_at(b, k);
    if dn == 0 || dn > 2 {
        return None;
    }
    let d = num(b, k, dn) as u32;
    let mut end = k + dn;
    let e = skip_spaces(b, end, 1);
    if b.get(e) == Some(&b'.') {
        if b.get(e + 1).is_some_and(u8::is_ascii_digit) {
            return None;
        }
        end = e + 1;
    }
    if b.get(end).is_some_and(u8::is_ascii_digit) || !(1..=12).contains(&m) || d == 0 || d > 31 {
        return None;
    }
    Some((m, d, end))
}

fn parse_weekday(t: &str, from: usize) -> Option<Weekday> {
    let mut p = from;
    if let Some(c) = next_char(t, p) {
        if is_hspace(c) {
            p += c.len_utf8();
        }
    }
    let open = next_char(t, p)?;
    if open != '(' && open != '（' {
        return None;
    }
    let inner_start = p + open.len_utf8();
    let c = next_char(t, inner_start)?;
    let idx = WD.iter().position(|&w| w == c)?;
    let mut inner_end = inner_start + c.len_utf8();
    if t[inner_end..].starts_with("요일") {
        inner_end += "요일".len();
    }
    let close = next_char(t, inner_end)?;
    if close != ')' && close != '）' {
        return None;
    }
    Some(Weekday {
        paren_start: p,
        inner_start,
        inner_end,
        paren_end: inner_end + close.len_utf8(),
        idx,
    })
}

fn tilde(c: char) -> bool {
    matches!(c, '~' | '∼' | '～' | '〜')
}

/// Reports format and weekday problems of one parsed date; returns where it ends.
fn report(cx: &mut Ctx, p: &Parsed, canonical: &str, what: &str) -> usize {
    let t = cx.t;
    let wd = parse_weekday(t, p.core_end);
    let core_span_end = wd.as_ref().map_or(p.core_end, |w| w.paren_start);
    if t[p.start..core_span_end] != *canonical {
        cx.push(
            p.start..core_span_end,
            "date",
            format!(
                "{what}는 ‘{canonical}’처럼 숫자로 쓰고 연·월·일 글자 대신 마침표를 찍으며, 월·일에 0을 붙이지 않고 사이를 한 칸 띄웁니다."
            ),
            Some(String::from(canonical)),
        );
    }
    let mut end = p.core_end;
    if let Some(w) = wd {
        let actual = weekday(p.y, p.m, p.d);
        let inner = &t[w.inner_start..w.inner_end];
        if w.idx != actual {
            cx.push(
                w.inner_start..w.inner_end,
                "date-weekday",
                format!(
                    "{}년 {}월 {}일은 {}입니다(적힌 요일: {inner}).",
                    p.y, p.m, p.d, WD_LONG[actual]
                ),
                Some(String::from(WD[actual])),
            );
        } else if inner.chars().count() > 1 {
            cx.push(
                w.inner_start..w.inner_end,
                "date-weekday",
                format!("요일은 괄호 안에 한 글자로 씁니다: ({}).", WD[actual]),
                Some(String::from(WD[actual])),
            );
        }
        end = w.paren_end;
    }
    end
}

pub(crate) fn scan(cx: &mut Ctx) {
    let t = cx.t;
    let b = t.as_bytes();
    let mut i = 0;
    let mut anchor: Option<(i64, u32, u32)> = None;
    while i < b.len() {
        let c = match next_char(t, i) {
            Some(c) => c,
            None => break,
        };
        if !(c.is_ascii_digit() || apostrophe(c)) || !left_ok(t, i) {
            i += c.len_utf8();
            continue;
        }
        if let Some((p, year_text)) = parse_numeric(t, i).or_else(|| parse_korean(t, i)) {
            if p.d == 0 {
                let canonical = format!("{year_text}. {}.", p.m);
                if t[p.start..p.core_end] != *canonical {
                    cx.push(
                        p.start..p.core_end,
                        "date",
                        format!(
                            "연월은 ‘{canonical}’처럼 숫자 뒤에 모두 마침표를 찍고 한 칸 띄웁니다."
                        ),
                        Some(canonical),
                    );
                }
                i = p.core_end.max(i + 1);
                continue;
            }
            let canonical = format!("{year_text}. {}. {}.", p.m, p.d);
            anchor = Some((p.y, p.m, p.d));
            let mut end = report(cx, &p, &canonical, "날짜");
            end = continuation(cx, end, p.y, p.m).unwrap_or(end);
            i = end.max(i + 1);
            continue;
        }
        // 12월 9일(수) without a year
        if c.is_ascii_digit() && !prev_char(t, i).is_some_and(|c| c.is_ascii_digit()) {
            if let Some((m, d, e)) = parse_md_korean_tail(t, i) {
                if parse_weekday(t, e).is_some() {
                    if let Some(y) = anchor.and_then(|a| nearest_year(a, m, d)) {
                        let p = Parsed {
                            start: i,
                            core_end: e,
                            y,
                            m,
                            d,
                        };
                        let canonical = format!("{m}. {d}.");
                        let end = report(cx, &p, &canonical, "날짜");
                        i = end;
                        continue;
                    }
                    // year unknown: only the format
                    let canonical = format!("{m}. {d}.");
                    let span_end = parse_weekday(t, e).map_or(e, |w| w.paren_start);
                    cx.push(
                        i..span_end,
                        "date",
                        format!("날짜는 ‘{canonical}’처럼 월·일 글자 대신 마침표를 찍어 씁니다."),
                        Some(canonical),
                    );
                    i = span_end;
                    continue;
                }
            }
        }
        i += c.len_utf8();
    }
}

/// The year of a year-less date: the one of the last full date before it,
/// or the year next to it when that puts the two dates closer together.
fn nearest_year(anchor: (i64, u32, u32), m: u32, d: u32) -> Option<i64> {
    let (y0, m0, d0) = anchor;
    let key = |y: i64, m: u32, d: u32| y * 372 + i64::from(m) * 31 + i64::from(d);
    let base = key(y0, m0, d0);
    let mut best: Option<(i64, i64)> = None;
    for y in [y0 - 1, y0, y0 + 1] {
        if d > days_in_month(y, m) {
            continue;
        }
        let dist = (key(y, m, d) - base).abs();
        if best.is_none_or(|(_, bd)| dist < bd) {
            best = Some((y, dist));
        }
    }
    best.map(|(y, _)| y)
}

/// After a full date: `~ 8. 2.(금)` or `~8.2`; returns where the partial ends.
fn continuation(cx: &mut Ctx, end: usize, y: i64, m0: u32) -> Option<usize> {
    let t = cx.t;
    let k = skip_hspace(t, end);
    let c = next_char(t, k)?;
    if !tilde(c) {
        return None;
    }
    let k2 = skip_hspace(t, k + c.len_utf8());
    if parse_numeric(t, k2).is_some() || parse_korean(t, k2).is_some() {
        return None;
    }
    let (m, d, e) = parse_partial(t, k2)?;
    let y = if m < m0 { y + 1 } else { y };
    if d > days_in_month(y, m) {
        return None;
    }
    // a time range such as 09:00~13:30 is not a date
    if t[k2..e].contains(':') {
        return None;
    }
    let p = Parsed {
        start: k2,
        core_end: e,
        y,
        m,
        d,
    };
    let canonical = format!("{m}. {d}.");
    Some(report(cx, &p, &canonical, "기간의 끝 날짜"))
}
