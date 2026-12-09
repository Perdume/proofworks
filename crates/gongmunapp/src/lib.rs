//! 공문서 점검기 (gongmunapp): the product around the [`gongmun`] engine.
//!
//! A clerk pastes a public-document body as the Hangul word processor copies
//! it (line breaks, tabs and full-width spaces kept) and sees every notation
//! slip of the 「행정업무운영 편람」 underlined with the reason and the page it
//! comes from; fixes one, one kind or everything; compares before and after;
//! and copies the result. Two converters sit beside it: amounts to the
//! `금113,560원(금일십일만삼천오백육십원)` form (and back), and dates and times to
//! `2026. 12. 9.(수) 15:00`.
//!
//! Operations shared by the command line and the WebAssembly module take the
//! text as bytes and a JSON options object, and return a JSON metadata object
//! and bytes (`[u32 LE: JSON length][JSON][bytes]` across the WebAssembly
//! boundary, see the `wasm` module):
//!
//! | op | input | options | metadata | bytes |
//! |---|---|---|---|---|
//! | `check` | text | `colon_both`, `petition`, `require_end` | `findings` (byte and UTF-16 ranges, rule, level, title, text, message, fix, source), `groups`, `count`, `fixable` | — |
//! | `fix` | text | `rules` (ids; empty = all) + check options | `changed`, `left`, `left_fixable` | fixed text |
//! | `apply` | text | `pick` (`[start, end, rule]` of findings) + check options | `applied`, `missing` | text with those fixes |
//! | `amount` | `113560`, `113,560원`, `일십일만삼천오백육십`, `1억 2,500만`, `21,345천원` | — | `value`, `digits`, `hangul`, `text`, `from` | — |
//! | `datetime` | a few dates and times | `weekday` | `findings`, `changed`, `weekdays` | converted text |
//! | `diff` | text before | `after` | `segments` (`[sign, text]`), `changes` | — |
//! | `rules` | — | — | `rules`, `edition`, `guide` | — |
//!
//! An error is metadata too: `{"error": code, "message": 쉬운 한국어}`.
#![deny(unsafe_code)]

pub mod diff;
pub mod json;
#[cfg(target_arch = "wasm32")]
pub mod wasm;

use std::fmt::Write as _;

use gongmun::{Finding, Options};
use json::{Json, push_str};

/// Metadata (JSON text) and bytes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Output {
    pub meta: String,
    pub data: Vec<u8>,
}

/// `{"error": code, "message": message}` and no bytes.
pub fn error(code: &str, message: &str) -> Output {
    let mut m = String::from("{\"error\":");
    push_str(&mut m, code);
    m.push_str(",\"message\":");
    push_str(&mut m, message);
    m.push('}');
    Output {
        meta: m,
        data: Vec::new(),
    }
}

/// UTF-8 text, invalid sequences replaced by U+FFFD; the count of replacements.
/// A byte order mark is kept: offsets stay those of the input.
pub fn decode(input: &[u8]) -> (String, usize) {
    match std::str::from_utf8(input) {
        Ok(s) => (s.to_owned(), 0),
        Err(_) => {
            let mut lossy = 0;
            let mut out = String::with_capacity(input.len());
            for chunk in input.utf8_chunks() {
                out.push_str(chunk.valid());
                if !chunk.invalid().is_empty() {
                    out.push('\u{FFFD}');
                    lossy += 1;
                }
            }
            (out, lossy)
        }
    }
}

/// Check options from JSON: `colon_both` (쌍점 양쪽 띄움 허용), `petition`
/// (민원 문서 모드), `require_end` (default true: the text is a whole body).
pub fn options(o: &Json) -> Options {
    let flag = |k: &str, d: bool| o.get(k).and_then(Json::as_bool).unwrap_or(d);
    Options {
        colon_both_sides: flag("colon_both", false),
        petition: flag("petition", false),
        require_end: flag("require_end", true),
    }
}

fn push_num(out: &mut String, n: usize) {
    out.push_str(&n.to_string());
}

/// Findings per rule, in the engine's rule order: `[{rule, title, level, count, fixable}]`.
fn groups_json(found: &[Finding]) -> String {
    let mut o = String::from("[");
    let mut first = true;
    for r in gongmun::RULES {
        let count = found.iter().filter(|f| f.rule_id == r.id).count();
        if count == 0 {
            continue;
        }
        let fixable = found
            .iter()
            .filter(|f| f.rule_id == r.id && f.fix.is_some())
            .count();
        if !first {
            o.push(',');
        }
        first = false;
        o.push_str("{\"rule\":");
        push_str(&mut o, r.id);
        o.push_str(",\"title\":");
        push_str(&mut o, r.title);
        o.push_str(",\"level\":");
        push_str(&mut o, r.level.as_str());
        o.push_str(",\"count\":");
        push_num(&mut o, count);
        o.push_str(",\"fixable\":");
        push_num(&mut o, fixable);
        o.push('}');
    }
    o.push(']');
    o
}

/// Findings as JSON, the same text as [`gongmun::findings_json`], in one
/// pass: the UTF-16 offsets advance with the findings (sorted by start)
/// instead of counting from the start of the text for each one, so a long
/// document with many findings stays linear.
pub fn findings_json(text: &str, findings: &[Finding]) -> String {
    let mut o = String::with_capacity(16 + findings.len() * 320);
    o.push('[');
    let (mut byte, mut u16) = (0usize, 0usize);
    let u16_len = |s: &str| -> usize { s.chars().map(char::len_utf16).sum() };
    for (k, f) in findings.iter().enumerate() {
        if k > 0 {
            o.push(',');
        }
        let (a, b) = (f.span.start, f.span.end);
        let u0 = if a >= byte {
            u16 + u16_len(&text[byte..a])
        } else {
            u16_len(&text[..a])
        };
        (byte, u16) = (a, u0);
        let u1 = u0 + u16_len(&text[a..b]);
        let _ = write!(
            o,
            "{{\"start\":{a},\"end\":{b},\"u16_start\":{u0},\"u16_end\":{u1},\"rule\":"
        );
        push_str(&mut o, f.rule_id);
        o.push_str(",\"level\":");
        push_str(&mut o, f.level.as_str());
        o.push_str(",\"title\":");
        push_str(&mut o, gongmun::rule(f.rule_id).map_or("", |r| r.title));
        o.push_str(",\"text\":");
        push_str(&mut o, &text[a..b]);
        o.push_str(",\"message\":");
        push_str(&mut o, &f.message);
        o.push_str(",\"fix\":");
        match &f.fix {
            Some(x) => push_str(&mut o, x),
            None => o.push_str("null"),
        }
        o.push_str(",\"source\":");
        push_str(&mut o, f.source);
        o.push('}');
    }
    o.push(']');
    o
}

/// `check`: every finding, with byte and UTF-16 ranges.
pub fn op_check(input: &[u8], o: &Json) -> Output {
    let (text, lossy) = decode(input);
    let found = gongmun::check(&text, &options(o));
    let fixable = found.iter().filter(|f| f.fix.is_some()).count();
    let mut m = String::with_capacity(64 + found.len() * 256);
    m.push_str("{\"count\":");
    push_num(&mut m, found.len());
    m.push_str(",\"fixable\":");
    push_num(&mut m, fixable);
    m.push_str(",\"lossy\":");
    push_num(&mut m, lossy);
    m.push_str(",\"groups\":");
    m.push_str(&groups_json(&found));
    m.push_str(",\"findings\":");
    m.push_str(&findings_json(&text, &found));
    m.push('}');
    Output {
        meta: m,
        data: Vec::new(),
    }
}

fn rule_ids(o: Option<&Json>) -> Result<Vec<&'static str>, String> {
    let mut ids = Vec::new();
    let Some(v) = o else { return Ok(ids) };
    let arr = v.as_arr().ok_or("rules must be a list of rule ids")?;
    for x in arr {
        let id = x.as_str().ok_or("rules must be a list of rule ids")?;
        let r = gongmun::rule(id).ok_or_else(|| format!("unknown rule {id}"))?;
        ids.push(r.id);
    }
    Ok(ids)
}

fn left_json(m: &mut String, text: &str, opts: &Options) {
    let left = gongmun::check(text, opts);
    m.push_str(",\"left\":");
    push_num(m, left.len());
    m.push_str(",\"left_fixable\":");
    push_num(m, left.iter().filter(|f| f.fix.is_some()).count());
}

/// `fix`: every mechanical fix of the given rules (all when `rules` is empty
/// or absent), repeated until nothing fixable is left.
pub fn op_fix(input: &[u8], o: &Json) -> Output {
    let (text, _) = decode(input);
    let ids = match rule_ids(o.get("rules")) {
        Ok(v) => v,
        Err(e) => return error("rules", &e),
    };
    let opts = options(o);
    let fixed = gongmun::fix_all_with(&text, &ids, &opts);
    let mut m = format!("{{\"changed\":{}", fixed != text);
    left_json(&mut m, &fixed, &opts);
    m.push('}');
    Output {
        meta: m,
        data: fixed.into_bytes(),
    }
}

/// `apply`: the fixes of the picked findings (`[start, end, rule]`, byte
/// offsets as `check` reports them), once.
pub fn op_apply(input: &[u8], o: &Json) -> Output {
    let (text, _) = decode(input);
    let Some(picks) = o.get("pick").and_then(Json::as_arr) else {
        return error("pick", "pick must be a list of [start, end, rule]");
    };
    let mut want: Vec<(usize, usize, &str)> = Vec::with_capacity(picks.len());
    for p in picks {
        let a = p.as_arr().unwrap_or(&[]);
        match (
            a.first().and_then(Json::as_usize),
            a.get(1).and_then(Json::as_usize),
            a.get(2).and_then(Json::as_str),
        ) {
            (Some(s), Some(e), Some(r)) if a.len() == 3 => want.push((s, e, r)),
            _ => return error("pick", "pick must be a list of [start, end, rule]"),
        }
    }
    let opts = options(o);
    let found = gongmun::check(&text, &opts);
    let mut chosen: Vec<Finding> = Vec::new();
    let mut missing = 0;
    for &(s, e, r) in &want {
        match found
            .iter()
            .find(|f| f.span.start == s && f.span.end == e && f.rule_id == r && f.fix.is_some())
        {
            Some(f) => chosen.push(f.clone()),
            None => missing += 1,
        }
    }
    let out = gongmun::apply(&text, &chosen);
    let mut m = format!("{{\"applied\":{},\"missing\":{missing}", chosen.len());
    left_json(&mut m, &out, &opts);
    m.push('}');
    Output {
        meta: m,
        data: out.into_bytes(),
    }
}

/// A token of an amount.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Tok {
    Num(u128),
    Small(u128),
    Big(u128),
}

/// What an amount was written in.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum AmountForm {
    /// `113560`, `113,560원`
    Digits,
    /// `일십일만삼천오백육십`, `금십만원정`
    Hangul,
    /// `1억 2,500만`, `21,345천원`, `3천5백`
    Mixed,
}

impl AmountForm {
    pub fn id(self) -> &'static str {
        match self {
            AmountForm::Digits => "digits",
            AmountForm::Hangul => "hangul",
            AmountForm::Mixed => "mixed",
        }
    }
}

/// Reads an amount written in digits, in Korean, or mixed: spaces, commas,
/// `금`, `₩`, `원`, `정` and a parenthesised reading after it are ignored;
/// `일` before a unit may be left out (`십만` = `일십만`); `21,345천원` is
/// 21,345,000. Up to `u64::MAX`.
pub fn parse_amount(s: &str) -> Result<(u64, AmountForm), String> {
    let mut core: String = s.split(['(', '（']).next().unwrap_or("").to_string();
    core.retain(|c| !c.is_whitespace() && c != ',' && c != '_');
    let mut t = core.as_str();
    for p in ["금", "₩", "\\", "￦"] {
        t = t.strip_prefix(p).unwrap_or(t);
    }
    loop {
        let before = t.len();
        for x in ["정", "원", "整"] {
            t = t.strip_suffix(x).unwrap_or(t);
        }
        if t.len() == before {
            break;
        }
    }
    if t.is_empty() {
        return Err(String::from("금액을 숫자나 한글로 적어 주세요."));
    }
    let mut toks = Vec::new();
    let (mut ascii, mut hangul) = (false, false);
    let mut cs = t.chars().peekable();
    while let Some(c) = cs.next() {
        if c.is_ascii_digit() {
            ascii = true;
            let mut v: u128 = u128::from(c as u8 - b'0');
            while let Some(&d) = cs.peek().filter(|d| d.is_ascii_digit()) {
                v = v
                    .checked_mul(10)
                    .and_then(|v| v.checked_add(u128::from(d as u8 - b'0')))
                    .ok_or("너무 큰 금액이에요.")?;
                cs.next();
            }
            toks.push(Tok::Num(v));
            continue;
        }
        hangul = true;
        let tok = match c {
            '영' | '공' => Tok::Num(0),
            '일' | '壹' => Tok::Num(1),
            '이' | '貳' => Tok::Num(2),
            '삼' | '參' => Tok::Num(3),
            '사' => Tok::Num(4),
            '오' => Tok::Num(5),
            '육' | '륙' => Tok::Num(6),
            '칠' => Tok::Num(7),
            '팔' => Tok::Num(8),
            '구' => Tok::Num(9),
            '십' | '拾' => Tok::Small(10),
            '백' | '百' => Tok::Small(100),
            '천' | '千' => Tok::Small(1000),
            '만' | '萬' => Tok::Big(10_000),
            '억' | '億' => Tok::Big(100_000_000),
            '조' | '兆' => Tok::Big(1_000_000_000_000),
            '경' | '京' => Tok::Big(10_000_000_000_000_000),
            _ => return Err(format!("‘{c}’은(는) 금액으로 읽을 수 없어요.")),
        };
        toks.push(tok);
    }
    let big = |e: &str| String::from(e);
    let (mut total, mut section): (u128, u128) = (0, 0);
    let mut cur: Option<u128> = None;
    let mut last_big = u128::MAX;
    let mut last_small = u128::MAX;
    for tok in toks {
        match tok {
            Tok::Num(v) => {
                if cur.is_some() {
                    return Err(big("숫자가 단위 없이 이어져 있어요."));
                }
                cur = Some(v);
            }
            Tok::Small(u) => {
                // 천 then 백 then 십 inside one group; `21,345천` (a number
                // of thousands) is allowed as the whole group
                let n = cur.take().unwrap_or(1);
                if u >= last_small || (n >= 10 && section != 0) {
                    return Err(big("천·백·십의 차례가 맞지 않아요."));
                }
                last_small = if n >= 10 { 0 } else { u };
                section = section
                    .checked_add(n.checked_mul(u).ok_or("너무 큰 금액이에요.")?)
                    .ok_or("너무 큰 금액이에요.")?;
            }
            Tok::Big(u) => {
                if u >= last_big {
                    return Err(big("만·억·조·경의 차례가 맞지 않아요."));
                }
                last_big = u;
                last_small = u128::MAX;
                section += cur.take().unwrap_or(0);
                if section == 0 {
                    section = 1;
                }
                if section >= 10_000 && !ascii {
                    return Err(big("만·억·조·경의 차례가 맞지 않아요."));
                }
                total = total
                    .checked_add(section.checked_mul(u).ok_or("너무 큰 금액이에요.")?)
                    .ok_or("너무 큰 금액이에요.")?;
                section = 0;
            }
        }
    }
    section += cur.unwrap_or(0);
    total = total.checked_add(section).ok_or("너무 큰 금액이에요.")?;
    let v = u64::try_from(total).map_err(|_| big("너무 큰 금액이에요."))?;
    let form = match (ascii, hangul) {
        (true, false) => AmountForm::Digits,
        (false, true) => AmountForm::Hangul,
        _ => AmountForm::Mixed,
    };
    Ok((v, form))
}

/// `amount`: the 공문 form of an amount.
pub fn op_amount(input: &[u8], _o: &Json) -> Output {
    let (text, _) = decode(input);
    if text.trim().is_empty() {
        return Output {
            meta: "{\"empty\":true}".into(),
            data: Vec::new(),
        };
    }
    match parse_amount(&text) {
        Err(e) => error("amount", &e),
        Ok((v, form)) => {
            let mut m = String::from("{\"value\":");
            push_str(&mut m, &v.to_string());
            m.push_str(",\"digits\":");
            push_str(&mut m, &gongmun::commas(v));
            m.push_str(",\"hangul\":");
            push_str(&mut m, &gongmun::amount_hangul(v));
            m.push_str(",\"text\":");
            push_str(&mut m, &gongmun::amount_text(v));
            m.push_str(",\"from\":");
            push_str(&mut m, form.id());
            m.push('}');
            Output {
                meta: m,
                data: Vec::new(),
            }
        }
    }
}

/// Rules the date and time converter applies.
pub const DATETIME_RULES: [&str; 4] = ["date", "date-weekday", "time", "range"];

const WEEKDAYS: [&str; 7] = ["일", "월", "화", "수", "목", "금", "토"];

/// Puts `(요일)` after every full date `2026. 12. 9.` that has none.
/// Returns the text and the number of weekdays added.
pub fn add_weekdays(t: &str) -> (String, usize) {
    let b = t.as_bytes();
    // digits at i, at most `max` of them: (value, count)
    let num = |i: usize, max: usize| -> (u32, usize) {
        let mut j = i;
        let mut v: u32 = 0;
        while j < b.len() && j - i < max && b[j].is_ascii_digit() {
            v = v * 10 + u32::from(b[j] - b'0');
            j += 1;
        }
        (v, j - i)
    };
    // `YYYY. M. D.` at i: (year, month, day, end)
    let date_at = |i: usize| -> Option<(u32, u32, u32, usize)> {
        let (y, ly) = num(i, 5);
        let mut j = i + ly;
        if ly != 4 || b.get(j..j + 2) != Some(b". ") {
            return None;
        }
        j += 2;
        let (m, lm) = num(j, 3);
        j += lm;
        if !(1..=2).contains(&lm) || b.get(j..j + 2) != Some(b". ") {
            return None;
        }
        j += 2;
        let (d, ld) = num(j, 3);
        j += ld;
        if !(1..=2).contains(&ld) || b.get(j) != Some(&b'.') {
            return None;
        }
        Some((y, m, d, j + 1))
    };
    let mut out = String::with_capacity(t.len() + 16);
    let (mut last, mut added, mut i) = (0, 0, 0);
    while i < b.len() {
        if !b[i].is_ascii_digit() || (i > 0 && b[i - 1].is_ascii_digit()) {
            i += 1;
            continue;
        }
        let Some((y, m, d, end)) = date_at(i) else {
            i += 1;
            continue;
        };
        let valid = (1..=12).contains(&m) && d >= 1 && d <= days_in_month(i64::from(y), m);
        let followed = matches!(b.get(end), Some(b'(') | Some(b'0'..=b'9'));
        if valid && !followed {
            out.push_str(&t[last..end]);
            out.push('(');
            out.push_str(WEEKDAYS[gongmun::weekday(i64::from(y), m, d)]);
            out.push(')');
            last = end;
            added += 1;
        }
        i = end;
    }
    out.push_str(&t[last..]);
    (out, added)
}

fn days_in_month(y: i64, m: u32) -> u32 {
    match m {
        2 if (y % 4 == 0 && y % 100 != 0) || y % 400 == 0 => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    }
}

/// `datetime`: dates, weekdays, times and ranges converted; with `weekday`
/// true, `(요일)` added after full dates that have none.
pub fn op_datetime(input: &[u8], o: &Json) -> Output {
    let (text, _) = decode(input);
    let opts = Options {
        require_end: false,
        ..options(o)
    };
    let found: Vec<Finding> = gongmun::check(&text, &opts)
        .into_iter()
        .filter(|f| DATETIME_RULES.contains(&f.rule_id))
        .collect();
    let mut out = gongmun::fix_all_with(&text, &DATETIME_RULES, &opts);
    let mut weekdays = 0;
    if o.get("weekday").and_then(Json::as_bool).unwrap_or(false) {
        (out, weekdays) = add_weekdays(&out);
    }
    let mut m = format!(
        "{{\"changed\":{},\"weekdays\":{weekdays},\"findings\":",
        out != text
    );
    m.push_str(&findings_json(&text, &found));
    m.push('}');
    Output {
        meta: m,
        data: out.into_bytes(),
    }
}

/// `diff`: the input compared with the `after` option.
pub fn op_diff(input: &[u8], o: &Json) -> Output {
    let (before, _) = decode(input);
    let Some(after) = o.get("after").and_then(Json::as_str) else {
        return error("after", "after must be the text to compare with");
    };
    let segs = diff::diff(&before, after);
    let mut m = format!("{{\"changes\":{},\"segments\":[", diff::changes(&segs));
    for (k, s) in segs.iter().enumerate() {
        if k > 0 {
            m.push(',');
        }
        m.push('[');
        push_str(&mut m, s.kind.sign());
        m.push(',');
        push_str(&mut m, &s.text);
        m.push(']');
    }
    m.push_str("]}");
    Output {
        meta: m,
        data: Vec::new(),
    }
}

/// `rules`: the rule table and the editions the page numbers refer to.
pub fn op_rules(_input: &[u8], _o: &Json) -> Output {
    let mut m = String::from("{\"rules\":");
    m.push_str(&gongmun::rules_json());
    m.push_str(",\"edition\":");
    push_str(&mut m, gongmun::EDITION);
    m.push_str(",\"guide\":");
    push_str(&mut m, gongmun::GUIDE);
    m.push('}');
    Output {
        meta: m,
        data: Vec::new(),
    }
}

/// Run an operation by name with JSON options text.
pub fn run(op: &str, input: &[u8], opts: &[u8]) -> Output {
    let o = match std::str::from_utf8(opts)
        .map_err(|e| e.to_string())
        .and_then(json::parse)
    {
        Ok(o) => o,
        Err(e) => return error("options", &e),
    };
    match op {
        "check" => op_check(input, &o),
        "fix" => op_fix(input, &o),
        "apply" => op_apply(input, &o),
        "amount" => op_amount(input, &o),
        "datetime" => op_datetime(input, &o),
        "diff" => op_diff(input, &o),
        "rules" => op_rules(input, &o),
        _ => error("op", "unknown operation"),
    }
}

/// `[u32 LE: JSON length][JSON][bytes]`.
pub fn frame(o: &Output) -> Vec<u8> {
    let mut v = Vec::with_capacity(4 + o.meta.len() + o.data.len());
    v.extend_from_slice(&(o.meta.len() as u32).to_le_bytes());
    v.extend_from_slice(o.meta.as_bytes());
    v.extend_from_slice(&o.data);
    v
}

#[cfg(test)]
mod tests {
    use super::*;

    fn meta(o: &Output) -> Json {
        json::parse(&o.meta).unwrap()
    }

    #[test]
    fn amounts_in_every_form() {
        for (s, v, f) in [
            ("113560", 113_560, AmountForm::Digits),
            ("113,560원", 113_560, AmountForm::Digits),
            (
                "금113,560원(금일십일만삼천오백육십원)",
                113_560,
                AmountForm::Digits,
            ),
            ("₩ 1,000", 1000, AmountForm::Digits),
            ("일십일만삼천오백육십", 113_560, AmountForm::Hangul),
            ("금일십일만삼천오백육십원정", 113_560, AmountForm::Hangul),
            ("십만 원", 100_000, AmountForm::Hangul),
            ("만원", 10_000, AmountForm::Hangul),
            ("일억일만", 100_010_000, AmountForm::Hangul),
            ("영원", 0, AmountForm::Hangul),
            ("1억 2,500만 원", 125_000_000, AmountForm::Mixed),
            ("21,345천원", 21_345_000, AmountForm::Mixed),
            ("3천5백", 3500, AmountForm::Mixed),
            ("2만 5천", 25_000, AmountForm::Mixed),
            ("1억 25000", 100_025_000, AmountForm::Mixed),
            ("15,000만원", 150_000_000, AmountForm::Mixed),
            ("18446744073709551615", u64::MAX, AmountForm::Digits),
        ] {
            assert_eq!(parse_amount(s), Ok((v, f)), "{s}");
        }
        for s in [
            "",
            "원",
            "abc",
            "일이",
            "백천",
            "만억",
            "18446744073709551616",
            "구천구백구십구경구천구백구십구조",
            "삼만오천만",
        ] {
            assert!(parse_amount(s).is_err(), "{s} should be refused");
        }
    }

    #[test]
    fn hangul_amounts_agree_with_the_engine() {
        let mut s: u64 = 12345;
        for k in 0..20000u64 {
            s ^= s << 13;
            s ^= s >> 7;
            s ^= s << 17;
            let v = match k % 4 {
                0 => s % 10_000,
                1 => s % 100_000_000,
                2 => s % 10_000_000_000_000_000,
                _ => s,
            };
            let h = gongmun::amount_hangul(v);
            assert_eq!(parse_amount(&h), Ok((v, AmountForm::Hangul)), "{v} {h}");
            assert_eq!(gongmun::parse_hangul_amount(&h), Some(u128::from(v)));
            assert_eq!(parse_amount(&gongmun::amount_text(v)).map(|x| x.0), Ok(v));
        }
    }

    #[test]
    fn weekdays_added_to_full_dates_only() {
        assert_eq!(
            add_weekdays(
                "2026. 12. 9. 15:00, 2026. 12. 9.(수), 12. 9., 2026. 2. 30., 2026. 12. 31."
            ),
            (
                "2026. 12. 9.(수) 15:00, 2026. 12. 9.(수), 12. 9., 2026. 2. 30., 2026. 12. 31.(목)"
                    .to_string(),
                2
            )
        );
        assert_eq!(
            add_weekdays("12026. 1. 1."),
            ("12026. 1. 1.".to_string(), 0)
        );
    }

    #[test]
    fn operations() {
        let t = "일시 : 2026.12.9(목) 오후 3시\n참가비: 113,560원\n";
        let c = run("check", t.as_bytes(), b"{}");
        let m = meta(&c);
        assert_eq!(m.get("count").unwrap().as_usize(), Some(6), "{}", c.meta);
        assert_eq!(m.get("fixable").unwrap().as_usize(), Some(6));
        let f = run("fix", t.as_bytes(), b"{}");
        assert_eq!(
            String::from_utf8(f.data.clone()).unwrap(),
            "일시: 2026. 12. 9.(수) 15:00\n참가비: 금113,560원(금일십일만삼천오백육십원)  끝.\n"
        );
        assert_eq!(meta(&f).get("left_fixable").unwrap().as_usize(), Some(0));
        let only = run("fix", t.as_bytes(), br#"{"rules":["colon"]}"#);
        assert_eq!(
            String::from_utf8(only.data.clone()).unwrap(),
            "일시: 2026.12.9(목) 오후 3시\n참가비: 113,560원\n"
        );
        // apply one finding by its range
        let a = run("apply", t.as_bytes(), br#"{"pick":[[24,35,"time"]]}"#);
        assert_eq!(
            meta(&a).get("applied").unwrap().as_usize(),
            Some(1),
            "{}",
            a.meta
        );
        assert_eq!(
            String::from_utf8(a.data.clone()).unwrap(),
            "일시 : 2026.12.9(목) 15:00\n참가비: 113,560원\n"
        );
        let miss = run("apply", t.as_bytes(), br#"{"pick":[[0,1,"time"]]}"#);
        assert_eq!(meta(&miss).get("missing").unwrap().as_usize(), Some(1));
        // options
        let colon = run(
            "check",
            "장소 : 본관".as_bytes(),
            br#"{"colon_both":true,"require_end":false}"#,
        );
        assert_eq!(meta(&colon).get("count").unwrap().as_usize(), Some(0));
        let hon = "교장선생님께서 오십니다.  끝.";
        assert_eq!(
            meta(&run("check", hon.as_bytes(), b"{}"))
                .get("count")
                .unwrap()
                .as_usize(),
            Some(1)
        );
        assert_eq!(
            meta(&run("check", hon.as_bytes(), br#"{"petition":true}"#))
                .get("count")
                .unwrap()
                .as_usize(),
            Some(0)
        );
        // datetime
        let d = run(
            "datetime",
            "2026-12-09 오후 3시 20분, 9:5에".as_bytes(),
            br#"{"weekday":true}"#,
        );
        assert_eq!(
            String::from_utf8(d.data.clone()).unwrap(),
            "2026. 12. 9.(수) 15:20, 09:05에"
        );
        assert_eq!(meta(&d).get("weekdays").unwrap().as_usize(), Some(1));
        // amount
        let am = meta(&run("amount", "113,560".as_bytes(), b"{}"));
        assert_eq!(
            am.get("text").unwrap().as_str(),
            Some("금113,560원(금일십일만삼천오백육십원)")
        );
        assert_eq!(
            meta(&run("amount", "열 냥".as_bytes(), b"{}"))
                .get("error")
                .unwrap()
                .as_str(),
            Some("amount")
        );
        // diff
        let df = meta(&run("diff", "a b".as_bytes(), br#"{"after":"a c"}"#));
        assert_eq!(df.get("changes").unwrap().as_usize(), Some(1));
        // errors are metadata
        for (op, opts) in [
            ("nope", "{}"),
            ("check", "{"),
            ("fix", r#"{"rules":["nope"]}"#),
            ("apply", "{}"),
            ("diff", "{}"),
        ] {
            assert!(
                meta(&run(op, b"x", opts.as_bytes())).get("error").is_some(),
                "{op} {opts}"
            );
        }
        let r = meta(&run("rules", b"", b""));
        assert_eq!(
            r.get("rules").unwrap().as_arr().unwrap().len(),
            gongmun::RULES.len()
        );
    }

    #[test]
    fn findings_json_is_the_engines_text() {
        let mut s: u64 = 99;
        let parts = [
            "2026.12.9",
            " ",
            "오후 3시",
            "\n",
            "가.",
            "1.",
            "113,560원",
            " : ",
            "😀",
            "\t",
            "\u{3000}",
            "워크샵",
            "계약시",
            "교장선생님",
            "\"",
            "\u{1}",
            "끝.",
            "붙임 1. 계획 1부",
        ];
        for _ in 0..3000 {
            let mut t = String::new();
            for _ in 0..(s % 30) {
                s ^= s << 13;
                s ^= s >> 7;
                s ^= s << 17;
                t.push_str(parts[(s % parts.len() as u64) as usize]);
            }
            s = s.wrapping_add(1);
            let found = gongmun::check(&t, &Options::default());
            assert_eq!(
                findings_json(&t, &found),
                gongmun::findings_json(&t, &found),
                "{t:?}"
            );
        }
    }

    #[test]
    fn invalid_utf8_is_replaced_not_refused() {
        let c = run("check", b"\xff 2026.12.9", br#"{"require_end":false}"#);
        let m = meta(&c);
        assert_eq!(m.get("lossy").unwrap().as_usize(), Some(1));
        assert_eq!(m.get("count").unwrap().as_usize(), Some(1));
    }
}
