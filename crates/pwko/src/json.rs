//! The report as JSON (the fields after `input`, `ok` and `findings` in
//! `pwko check --json`, and what the web page gets).

use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use crate::feedback::{Finding, crack_time_text};
use crate::{Match, Pattern, Report, Typed};

/// `s` as a JSON string: quotes, backslash, control characters, DEL and
/// U+2028/U+2029 escaped, so a line is always one object.
pub fn json_str(s: &str) -> String {
    let mut o = String::with_capacity(s.len() + 2);
    o.push('"');
    for c in s.chars() {
        match c {
            '"' => o.push_str("\\\""),
            '\\' => o.push_str("\\\\"),
            '\n' => o.push_str("\\n"),
            '\r' => o.push_str("\\r"),
            '\t' => o.push_str("\\t"),
            '\u{2028}' => o.push_str("\\u2028"),
            '\u{2029}' => o.push_str("\\u2029"),
            c if (c as u32) < 0x20 || c == '\u{7f}' => o.push_str(&format!("\\u{:04x}", c as u32)),
            c => o.push(c),
        }
    }
    o.push('"');
    o
}

/// A finite float as a JSON number.
fn num(x: f64) -> String {
    if !x.is_finite() {
        return "null".into();
    }
    if x == crate::math::floor(x) && x.abs() < 1e15 {
        return format!("{}", x as i64);
    }
    format!("{x:e}")
}

fn fixed3(x: f64) -> String {
    format!("{x:.3}")
}

fn typed_name(t: Typed) -> &'static str {
    match t {
        Typed::AsIs => "",
        Typed::HangulOnQwerty => "hangul_on_qwerty",
        Typed::QwertyInHangul => "qwerty_in_hangul",
    }
}

fn item(m: &Match) -> String {
    let mut f: Vec<String> = Vec::new();
    f.push(format!("\"pattern\":{}", json_str(m.pattern.name())));
    f.push(format!("\"start\":{},\"end\":{}", m.i, m.j + 1));
    f.push(format!("\"token\":{}", json_str(&m.token)));
    f.push(format!("\"guesses_log10\":{}", fixed3(m.guesses_log10)));
    if m.typed != Typed::AsIs {
        f.push(format!("\"typed\":{}", json_str(typed_name(m.typed))));
    }
    if !m.word.is_empty() {
        f.push(format!("\"word\":{}", json_str(&m.word)));
    }
    if !m.kind.is_empty() {
        f.push(format!("\"kind\":{}", json_str(m.kind)));
    }
    match m.pattern {
        Pattern::Dictionary => {
            if let Some(d) = m.dict {
                f.push(format!("\"list\":{},\"rank\":{}", json_str(d.name()), m.rank));
            }
            if m.reversed {
                f.push("\"reversed\":true".into());
            }
            if !m.l33t.is_empty() {
                let subs: Vec<String> = m
                    .l33t
                    .iter()
                    .map(|(k, v)| format!("[{},{}]", json_str(&k.to_string()), json_str(&v.to_string())))
                    .collect();
                f.push(format!("\"l33t\":[{}]", subs.join(",")));
            }
        }
        Pattern::Spatial => f.push(format!("\"turns\":{},\"shifted\":{}", m.turns, m.shifted_count)),
        Pattern::Repeat => {
            f.push(format!("\"base_token\":{},\"repeat_count\":{}", json_str(&m.base_token), num(m.repeat_count)))
        }
        Pattern::Sequence => f.push(format!("\"ascending\":{}", m.ascending)),
        Pattern::Date | Pattern::Birthday => {
            f.push(format!("\"year\":{},\"month\":{},\"day\":{}", m.year, m.month, m.day));
            if !m.separator.is_empty() {
                f.push(format!("\"separator\":{}", json_str(&m.separator)));
            }
        }
        _ => {}
    }
    format!("{{{}}}", f.join(","))
}

pub(crate) fn report(r: &Report) -> String {
    let times = [
        ("online_throttled", r.crack_times.online_throttled),
        ("online", r.crack_times.online),
        ("offline_slow", r.crack_times.offline_slow),
        ("offline_fast", r.crack_times.offline_fast),
    ];
    let times: Vec<String> = times
        .iter()
        .map(|(k, s)| {
            format!("{}:{{\"seconds\":{},\"text\":{}}}", json_str(k), num(*s), json_str(&crack_time_text(*s)))
        })
        .collect();
    let sugg: Vec<String> = r.suggestions.iter().map(|s| json_str(s)).collect();
    let seq: Vec<String> = r.sequence.iter().map(item).collect();
    format!(
        "{{\"score\":{},\"guesses_log10\":{},\"guesses\":{},\"crack_times\":{{{}}},\"warning\":{},\"suggestions\":[{}],\"sequence\":[{}],\"chars\":{},\"analyzed\":{}}}",
        r.score,
        fixed3(r.guesses_log10),
        num(r.guesses),
        times.join(","),
        json_str(&r.warning),
        sugg.join(","),
        seq.join(","),
        r.chars,
        r.analyzed
    )
}

/// A finding as a JSON object: rule, severity, message, and the span
/// (`start`, `end` in characters) and `token` when it has one.
pub fn finding(f: &Finding) -> String {
    let mut s = format!(
        "{{\"rule\":{},\"severity\":{},\"message\":{}",
        json_str(f.rule),
        json_str(f.severity.as_str()),
        json_str(&f.message)
    );
    if let Some((a, b)) = f.span {
        s += &format!(",\"start\":{a},\"end\":{b},\"token\":{}", json_str(&f.token));
    }
    s.push('}');
    s
}
