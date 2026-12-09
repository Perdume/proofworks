//! 시각: 24시각제 `15:20`, `07:09` (규정 제7조제5항, 2025 편람 49쪽).

use alloc::format;

use crate::Ctx;
use crate::text::{
    back_hspace, digits_at, is_hangul, next_char, num, prev_char, skip_hspace, skip_spaces,
};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Mer {
    Am,
    Pm,
    Dawn,
    Morning,
    Noon,
    Evening,
    Night,
}

const KO_MER: [(&str, Mer); 7] = [
    ("오전", Mer::Am),
    ("오후", Mer::Pm),
    ("새벽", Mer::Dawn),
    ("아침", Mer::Morning),
    ("낮", Mer::Noon),
    ("저녁", Mer::Evening),
    ("밤", Mer::Night),
];

const EN_MER: [(&str, Mer); 8] = [
    ("a.m.", Mer::Am),
    ("p.m.", Mer::Pm),
    ("A.M.", Mer::Am),
    ("P.M.", Mer::Pm),
    ("AM", Mer::Am),
    ("PM", Mer::Pm),
    ("am", Mer::Am),
    ("pm", Mer::Pm),
];

fn ko_mer_at(t: &str, i: usize) -> Option<(Mer, usize)> {
    if prev_char(t, i).is_some_and(is_hangul) {
        return None;
    }
    for (w, m) in KO_MER {
        if t[i..].starts_with(w) {
            return Some((m, i + w.len()));
        }
    }
    None
}

fn en_mer_at(t: &str, i: usize) -> Option<(Mer, usize)> {
    if prev_char(t, i).is_some_and(|c| c.is_ascii_alphabetic()) {
        return None;
    }
    for (w, m) in EN_MER {
        if t[i..].starts_with(w) {
            let e = i + w.len();
            if next_char(t, e).is_some_and(|c| c.is_ascii_alphanumeric()) {
                continue;
            }
            return Some((m, e));
        }
    }
    None
}

/// Converts an hour with a period of the day to 0..=23; `None` when invalid.
fn to24(h: u32, mer: Mer) -> Option<u32> {
    if h > 12 {
        return None;
    }
    Some(match mer {
        Mer::Am | Mer::Dawn | Mer::Morning => {
            if h == 12 {
                0
            } else {
                h
            }
        }
        Mer::Pm | Mer::Evening => {
            if h == 12 {
                12
            } else {
                h + 12
            }
        }
        Mer::Noon => {
            if (1..=6).contains(&h) {
                h + 12
            } else {
                h
            }
        }
        Mer::Night => {
            if h == 12 {
                0
            } else if h >= 6 {
                h + 12
            } else {
                h
            }
        }
    })
}

/// Hangul allowed right after `N시` (particles and time words), so that
/// `3시간`, `2시즌` and `수원시` are not times.
fn after_si_ok(c: Option<char>) -> bool {
    match c {
        None => true,
        Some(c) if !is_hangul(c) => true,
        Some(c) => matches!(
            c,
            '까' | '부'
                | '에'
                | '경'
                | '쯤'
                | '이'
                | '전'
                | '후'
                | '반'
                | '로'
                | '의'
                | '는'
                | '은'
                | '와'
                | '과'
                | '정'
                | '를'
                | '을'
                | '가'
                | '도'
                | '께'
                | '면'
        ),
    }
}

/// Whether `H:MM` without 오전/오후 stands where a time is expected (so that
/// ratios such as `1:10` are left alone).
fn time_context(t: &str, s: usize, e: usize) -> bool {
    let l = back_hspace(t, s);
    let before = &t[..l];
    for w in [
        "일시:", "시간:", "시각:", "일시", "시간", "시각", "부터", "때",
    ] {
        if before.ends_with(w) {
            return true;
        }
    }
    if let Some(c) = prev_char(t, l) {
        if c == ')' || c == '）' {
            return true;
        }
        if matches!(c, '~' | '∼' | '～' | '〜') {
            let l2 = back_hspace(t, l - c.len_utf8());
            if prev_char(t, l2).is_some_and(|c| c.is_ascii_digit()) {
                return true;
            }
        }
        if c == '.' && prev_char(t, l - 1).is_some_and(|c| c.is_ascii_digit()) && l != s {
            return true;
        }
    }
    let r = skip_hspace(t, e);
    let after = &t[r..];
    if let Some(c) = after.chars().next() {
        if matches!(c, '~' | '∼' | '～' | '〜') {
            let r2 = skip_hspace(t, r + c.len_utf8());
            if t.as_bytes().get(r2).is_some_and(u8::is_ascii_digit) {
                return true;
            }
        }
    }
    for w in ["까지", "부터", "에 ", "경", "쯤", "이후", "이전", "정각"] {
        if after.starts_with(w) {
            return true;
        }
    }
    after.starts_with('에') && !after[3..].chars().next().is_some_and(is_hangul)
}

struct Tok {
    start: usize,
    end: usize,
    h: u32,
    m: u32,
    mer: Option<Mer>,
    colon: bool,
}

/// `[오후 ]3시[ 20분|반]`, `[오후 ]3:20[ PM]`, `6 PM`.
fn parse_at(t: &str, i: usize) -> Option<Tok> {
    let b = t.as_bytes();
    let mut j = i;
    let mut mer = None;
    if let Some((m, e)) = ko_mer_at(t, i).or_else(|| en_mer_at(t, i)) {
        mer = Some(m);
        j = skip_spaces(b, e, 1);
    }
    let hn = digits_at(b, j);
    if hn == 0 || hn > 2 {
        return None;
    }
    if mer.is_none()
        && prev_char(t, j)
            .is_some_and(|c| c.is_ascii_alphanumeric() || matches!(c, ':' | '.' | ','))
    {
        return None;
    }
    let h = num(b, j, hn) as u32;
    let mut k = j + hn;
    // Korean form
    if t[k..].starts_with('시') {
        let si_end = k + '시'.len_utf8();
        if !after_si_ok(next_char(t, si_end)) || t[si_end..].starts_with("이상") {
            return None;
        }
        let mut end = si_end;
        let mut m = 0;
        let s2 = skip_spaces(b, si_end, 1);
        let mn = digits_at(b, s2);
        if (1..=2).contains(&mn) && t[s2 + mn..].starts_with('분') {
            m = num(b, s2, mn) as u32;
            end = s2 + mn + '분'.len_utf8();
            if next_char(t, end).is_some_and(|c| c == '간') {
                return None;
            }
        } else if t[s2..].starts_with('반')
            && !next_char(t, s2 + '반'.len_utf8()).is_some_and(is_hangul_word_char)
        {
            m = 30;
            end = s2 + '반'.len_utf8();
        }
        if h > 24 || m > 59 {
            return None;
        }
        return Some(Tok {
            start: i,
            end,
            h,
            m,
            mer,
            colon: false,
        });
    }
    // colon form
    if b.get(k) == Some(&b':') {
        let mn = digits_at(b, k + 1);
        if mn == 0 || mn > 2 {
            return None;
        }
        let m = num(b, k + 1, mn) as u32;
        let mut end = k + 1 + mn;
        if matches!(next_char(t, end), Some(':' | '.' | ',' | '/'))
            && t.as_bytes().get(end + 1).is_some_and(u8::is_ascii_digit)
        {
            return None;
        }
        if mer.is_none() {
            let s2 = skip_spaces(b, end, 1);
            if let Some((mm, e)) = en_mer_at(t, s2) {
                mer = Some(mm);
                end = e;
            }
        }
        if h > 24 || m > 59 {
            return None;
        }
        return Some(Tok {
            start: i,
            end,
            h,
            m,
            mer,
            colon: true,
        });
    }
    // `6 PM`, `6pm`
    if mer.is_none() {
        k = skip_spaces(b, k, 1);
        if let Some((mm, e)) = en_mer_at(t, k) {
            if h == 0 || h > 12 {
                return None;
            }
            return Some(Tok {
                start: i,
                end: e,
                h,
                m: 0,
                mer: Some(mm),
                colon: false,
            });
        }
    }
    None
}

fn is_hangul_word_char(c: char) -> bool {
    is_hangul(c)
        && !matches!(
            c,
            '까' | '부' | '에' | '경' | '쯤' | '이' | '전' | '후' | '로' | '의' | '는' | '은'
        )
}

pub(crate) fn scan(cx: &mut Ctx) {
    let t = cx.t;
    let b = t.as_bytes();
    let mut i = 0;
    while i < b.len() {
        let c = match next_char(t, i) {
            Some(c) => c,
            None => break,
        };
        let starts = c.is_ascii_digit() || ko_mer_at(t, i).is_some() || en_mer_at(t, i).is_some();
        if !starts || (c.is_ascii_digit() && prev_char(t, i).is_some_and(|p| p.is_ascii_digit())) {
            i += c.len_utf8();
            continue;
        }
        let Some(tok) = parse_at(t, i) else {
            i += c.len_utf8();
            continue;
        };
        i = tok.end;
        let text = &t[tok.start..tok.end];
        let (h24, ambiguous) = match tok.mer {
            Some(m) => match to24(tok.h, m) {
                Some(h) => (h, false),
                None => continue,
            },
            None => {
                if tok.colon && text.len() == 5 && text.as_bytes()[2] == b':' {
                    continue; // already HH:MM
                }
                if tok.colon && !time_context(t, tok.start, tok.end) {
                    continue;
                }
                (tok.h, (1..=6).contains(&tok.h))
            }
        };
        let canon = format!("{h24:02}:{:02}", tok.m);
        if text == canon {
            continue;
        }
        if ambiguous {
            let am = format!("{:02}:{:02}", tok.h, tok.m);
            let pm = format!("{:02}:{:02}", tok.h + 12, tok.m);
            cx.push(
                tok.start..tok.end,
                "time",
                format!(
                    "시각은 24시각제로 ‘시·분’ 글자 없이 쌍점으로 씁니다. 오전이면 ‘{am}’, 오후면 ‘{pm}’입니다(오전·오후가 없어 자동으로 고치지 않습니다)."
                ),
                None,
            );
            continue;
        }
        let mut msg = format!(
            "시각은 24시각제로 ‘시·분’ 글자와 오전·오후 없이 ‘{canon}’처럼 쓰고, 한 자리 숫자 앞에는 0을 붙입니다."
        );
        if tok.mer.is_none() && (7..=11).contains(&tok.h) {
            msg.push_str(&format!(
                " 오후라면 ‘{:02}:{:02}’입니다.",
                tok.h + 12,
                tok.m
            ));
        }
        cx.push(tok.start..tok.end, "time", msg, Some(canon));
    }
}
