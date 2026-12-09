//! What a change is about. A number's role comes from its neighbours: the unit after it
//! (`원`, `%`, `일`, `개월`, `조`), the word before it (`제`), a currency sign, a date written
//! with dots or dashes, the month before a day. A hunk gets the most important role of the
//! numbers it contains on either side; a hunk without numbers is words, unless it is a Korean
//! numeral amount (`일천만원정`), an item marker (`①`) or a weekday next to a date.

use core::ops::Range;

use crate::Class;
use crate::engine::Side;
use crate::token::{TokenKind, digit_value, is_enclosed, is_space};

pub(crate) fn classify(sa: &Side, sb: &Side, ra: &Range<usize>, rb: &Range<usize>) -> Class {
    let (x, y) = (&sa.text[ra.clone()], &sb.text[rb.clone()]);
    if x.chars().filter(|&c| !is_space(c)).eq(y.chars().filter(|&c| !is_space(c))) {
        return Class::Space;
    }
    let ka = sa.toks_in(ra);
    let kb = sb.toks_in(rb);
    let ka_keys = sa.toks[ka.clone()].iter().filter(|t| t.kind != TokenKind::Para).map(|t| t.key);
    let kb_keys = sb.toks[kb.clone()].iter().filter(|t| t.kind != TokenKind::Para).map(|t| t.key);
    if ka_keys.eq(kb_keys) {
        return Class::Format;
    }
    let mut best = Class::Text;
    for (s, r) in [(sa, &ka), (sb, &kb)] {
        for k in r.clone() {
            let c = token_class(s, k);
            if c < best {
                best = c;
            }
        }
    }
    if best == Class::Text {
        // A unit changed without its number: `30 일` → `30 개월`.
        for (s, r) in [(sa, &ka), (sb, &kb)] {
            if r.is_empty() {
                continue;
            }
            if let Some(p) = prev(s, r.start)
                && s.toks[p].kind == TokenKind::Number
            {
                let c = role(s, p);
                if c < best && c != Class::Number {
                    best = c;
                }
            }
        }
    }
    best
}

fn prev(s: &Side, k: usize) -> Option<usize> {
    (k > 0 && s.toks[k - 1].kind != TokenKind::Para).then(|| k - 1)
}

fn next(s: &Side, k: usize) -> Option<usize> {
    (k + 1 < s.toks.len() && s.toks[k + 1].kind != TokenKind::Para).then_some(k + 1)
}

fn text<'a>(s: &Side<'a>, k: Option<usize>) -> &'a str {
    k.map_or("", |k| s.tok_text(k))
}

fn kind(s: &Side, k: Option<usize>) -> Option<TokenKind> {
    k.map(|k| s.toks[k].kind)
}

fn token_class(s: &Side, k: usize) -> Class {
    let t = s.tok_text(k);
    match s.toks[k].kind {
        TokenKind::Number => role(s, k),
        TokenKind::Symbol if t.chars().next().is_some_and(is_enclosed) => Class::Clause,
        TokenKind::Word if korean_amount(t) => Class::Amount,
        TokenKind::Word if weekday(s, k) => Class::Date,
        _ => Class::Text,
    }
}

/// Integer part of a number token and its digit count.
fn int_value(t: &str) -> (u64, usize) {
    let mut v: u64 = 0;
    let mut n = 0;
    for c in t.chars() {
        if c == '.' {
            break;
        }
        if let Some(d) = digit_value(c) {
            v = v.saturating_mul(10).saturating_add(u64::from(d));
            n += 1;
        }
    }
    (v, n)
}

fn starts_any(t: &str, list: &[&str]) -> bool {
    list.iter().any(|p| t.starts_with(p))
}

const AMOUNT_UNITS: &[&str] = &[
    "원",
    "달러",
    "불",
    "엔",
    "위안",
    "유로",
    "파운드",
    "센트",
    "USD",
    "KRW",
    "EUR",
    "JPY",
    "CNY",
    "GBP",
    "won",
    "Won",
];
const NOT_AMOUNT: &[&str] = &[
    "원칙",
    "원본",
    "원래",
    "원인",
    "원고",
    "원상",
    "원활",
    "원장",
    "원작",
    "원문",
    "원서",
    "원형",
    "원자",
    "원료",
    "원소",
    "원점",
    "불가",
    "불이행",
    "불구",
    "불과",
    "불량",
    "불만",
    "엔진",
    "엔터",
];
const CURRENCY_PREFIX: &[&str] = &["₩", "￦", "$", "＄", "€", "£", "¥", "￥", "USD", "KRW", "EUR", "JPY", "CNY", "GBP"];
const MAGNITUDE: &[char] = &['십', '백', '천', '만', '억', '조', '경'];
const RATIO_UNITS: &[&str] = &["%", "％", "‰", "퍼센트", "프로", "분의", "할", "배", "bp", "퍼밀"];
const NOT_RATIO: &[&str] = &[
    "할인", "할부", "할당", "할증", "할애", "배상", "배송", "배정", "배분", "배달", "배치", "배포", "배서", "배제",
    "배출", "배당", "배열", "배경",
];
const NOT_TIME: &[&str] = &[
    "시간",
    "시행",
    "시장",
    "시험",
    "시설",
    "시스템",
    "시기",
    "시점",
    "시작",
    "시청",
    "시민",
    "시도",
    "시군",
    "시공",
    "시방",
    "시정",
    "시효",
    "시리즈",
];
const PERIOD_UNITS: &[&str] = &["개월", "개년", "주일", "주간", "영업일", "근무일", "시간", "년간", "일간", "달", "박"];
const NOT_WEEK: &[&str] = &["주식", "주주", "주소", "주택", "주의", "주요", "주문", "주차", "주민", "주관", "주최"];
const NOT_SECOND: &[&str] = &["초과", "초기", "초안", "초본", "초등", "초대", "초과분"];
const CLAUSE_UNITS: &[&str] = &["조", "항", "호", "장", "절", "관", "편", "목"];
const NOT_CLAUSE: &[&str] = &[
    "조건",
    "조치",
    "조정",
    "조사",
    "조직",
    "조합",
    "조회",
    "조달",
    "조성",
    "조례",
    "조원",
    "항공",
    "항구",
    "항목",
    "호텔",
    "호환",
    "호출",
    "장소",
    "장비",
    "장치",
    "장기",
    "장애",
    "장학",
    "절차",
    "절감",
    "절약",
    "관련",
    "관리",
    "관계",
    "관할",
    "관한",
    "편의",
    "편집",
    "편리",
    "목적",
    "목록",
    "목표",
    "목요일",
];

fn is_amount_unit(t: &str) -> bool {
    starts_any(t, AMOUNT_UNITS) && !starts_any(t, NOT_AMOUNT)
}

/// `3억`, `1,000만`, then 원 (in the same word or after more numbers: `3억 5천만 원`).
fn magnitude_then_won(s: &Side, k: usize) -> bool {
    let n = next(s, k);
    let t = text(s, n);
    let rest = t.trim_start_matches(MAGNITUDE);
    if rest.len() == t.len() {
        return false;
    }
    if !rest.is_empty() {
        return is_amount_unit(rest);
    }
    let mut cur = n;
    for _ in 0..6 {
        cur = cur.and_then(|c| next(s, c));
        let Some(c) = cur else { return false };
        let ct = s.tok_text(c);
        match s.toks[c].kind {
            TokenKind::Number => continue,
            TokenKind::Word if ct.trim_start_matches(MAGNITUDE).is_empty() => continue,
            TokenKind::Word => return is_amount_unit(ct.trim_start_matches(MAGNITUDE)),
            _ => return false,
        }
    }
    false
}

fn sep_char(s: &Side, k: usize) -> Option<char> {
    if s.toks[k].kind != TokenKind::Symbol {
        return None;
    }
    match s.tok_text(k) {
        "." | "．" => Some('.'),
        "-" | "－" | "‐" | "‑" => Some('-'),
        "/" | "／" => Some('/'),
        ":" | "：" => Some(':'),
        _ => None,
    }
}

/// Part of `2026. 12. 9.`, `2026-12-09`, `2026/12`, `15:00`.
fn date_chain(s: &Side, k: usize) -> bool {
    let mut sep: Option<char> = None;
    let mut first = k;
    let mut count = 1;
    let mut right_digits = 0;
    // Left.
    let mut cur = k;
    while let Some(p) = prev(s, cur) {
        let Some(c) = sep_char(s, p) else { break };
        if sep.is_some_and(|x| x != c) {
            break;
        }
        let Some(pp) = prev(s, p) else { break };
        if s.toks[pp].kind != TokenKind::Number {
            break;
        }
        sep = Some(c);
        count += 1;
        cur = pp;
        first = pp;
    }
    // Right.
    let mut cur = k;
    while let Some(n) = next(s, cur) {
        let Some(c) = sep_char(s, n) else { break };
        if sep.is_some_and(|x| x != c) {
            break;
        }
        let Some(nn) = next(s, n) else { break };
        if s.toks[nn].kind != TokenKind::Number {
            break;
        }
        sep = Some(c);
        count += 1;
        if right_digits == 0 {
            right_digits = int_value(s.tok_text(nn)).1;
        }
        cur = nn;
    }
    match sep {
        None => false,
        Some(':') => {
            // 15:00 — minutes have two digits (on whichever side of k they are).
            let (_, nd) = int_value(s.tok_text(k));
            count >= 2 && (right_digits == 2 || (first != k && nd == 2))
        }
        Some(_) => {
            if count >= 3 {
                return true;
            }
            let (v, nd) = int_value(s.tok_text(first));
            count == 2 && nd == 4 && (1900..=2199).contains(&v)
        }
    }
}

/// `2026.12`: a year and a month written as a decimal number.
fn year_month_decimal(t: &str) -> bool {
    let Some((i, f)) = t.split_once('.') else { return false };
    let (v, nd) = int_value(i);
    let (m, md) = int_value(f);
    nd == 4 && (1900..=2199).contains(&v) && (1..=2).contains(&md) && (1..=12).contains(&m)
}

fn month_before(s: &Side, k: usize) -> bool {
    let p = text(s, prev(s, k));
    (p.ends_with('월') && !p.ends_with("개월")) || p.ends_with('달')
}

/// `9일(목)`: the token after the day is an opening bracket and a weekday.
fn weekday_after(s: &Side, day_unit: Option<usize>) -> bool {
    let Some(u) = day_unit else { return false };
    let Some(o) = next(s, u) else { return false };
    if s.toks[o].kind != TokenKind::Open {
        return false;
    }
    next(s, o).is_some_and(|w| is_weekday_word(s.tok_text(w)))
}

fn is_weekday_word(t: &str) -> bool {
    let mut cs = t.chars();
    let Some(c) = cs.next() else { return false };
    let rest = cs.as_str();
    matches!(c, '월' | '화' | '수' | '목' | '금' | '토' | '일') && (rest.is_empty() || rest.starts_with("요일"))
}

/// A weekday word that belongs to a date: `목요일`, or `(목)` after a day.
fn weekday(s: &Side, k: usize) -> bool {
    let t = s.tok_text(k);
    if !is_weekday_word(t) {
        return false;
    }
    if t.contains("요일") {
        return true;
    }
    let Some(o) = prev(s, k) else { return false };
    if s.toks[o].kind != TokenKind::Open {
        return false;
    }
    let mut cur = Some(o);
    for _ in 0..3 {
        cur = cur.and_then(|c| prev(s, c));
        match kind(s, cur) {
            Some(TokenKind::Number) => return true,
            Some(TokenKind::Word) if text(s, cur).starts_with('일') => return true,
            Some(TokenKind::Symbol) => continue,
            _ => return false,
        }
    }
    false
}

fn hour_before(s: &Side, k: usize) -> bool {
    let p = prev(s, k);
    text(s, p).starts_with('시') && kind(s, p.and_then(|p| prev(s, p))) == Some(TokenKind::Number)
}

/// `금 일천만원정`, `구백사십만원`: Korean numerals ending in 원.
fn korean_amount(t: &str) -> bool {
    let t = t.strip_prefix("일금").or_else(|| t.strip_prefix('금')).unwrap_or(t);
    let Some(p) = t.find('원') else { return false };
    let num = &t[..p];
    !num.is_empty()
        && num.chars().all(|c| "영일이삼사오육칠팔구십백천만억조".contains(c))
        && num.chars().any(|c| MAGNITUDE.contains(&c))
}

/// The role of the number token `k`.
fn role(s: &Side, k: usize) -> Class {
    let t = s.tok_text(k);
    let p = prev(s, k);
    let n = next(s, k);
    let pt = text(s, p);
    let nt = text(s, n);
    let (v, nd) = int_value(t);
    // 제5조, 제 5 조
    if let Some(p) = p
        && s.toks[p].kind == TokenKind::Word
        && (pt == "제" || (pt.ends_with('제') && s.toks[p].end == s.toks[k].start))
    {
        return Class::Clause;
    }
    if is_amount_unit(nt) || magnitude_then_won(s, k) || CURRENCY_PREFIX.contains(&pt) {
        return Class::Amount;
    }
    if (starts_any(nt, RATIO_UNITS) && !starts_any(nt, NOT_RATIO)) || pt.ends_with("분의") {
        return Class::Ratio;
    }
    if date_chain(s, k) || year_month_decimal(t) {
        return Class::Date;
    }
    if nt.starts_with('년') && !nt.starts_with("년간") {
        return if nd == 4 && (1900..=2199).contains(&v) { Class::Date } else { Class::Period };
    }
    if nt.starts_with('월') && !nt.starts_with("월간") {
        return Class::Date;
    }
    if nt.starts_with('일') && !nt.starts_with("일간") {
        return if month_before(s, k) || weekday_after(s, n) { Class::Date } else { Class::Period };
    }
    if nt.starts_with('시') && !starts_any(nt, NOT_TIME) && v <= 24 {
        return Class::Date;
    }
    if nt.starts_with('분') {
        return if hour_before(s, k) { Class::Date } else { Class::Period };
    }
    if starts_any(nt, PERIOD_UNITS)
        || (nt.starts_with('주') && !starts_any(nt, NOT_WEEK) && v <= 104)
        || (nt.starts_with('초') && !starts_any(nt, NOT_SECOND))
        || nt.starts_with("년간")
        || nt.starts_with("일간")
    {
        return Class::Period;
    }
    if starts_any(nt, CLAUSE_UNITS) && !starts_any(nt, NOT_CLAUSE) {
        return Class::Clause;
    }
    Class::Number
}
