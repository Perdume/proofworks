//! Port of npm `brace-expansion`: 2.1.8 (with `balanced-match` 1.0.2, used by
//! minimatch 9.0.9) and 5.1.4 (with `balanced-match` 4.0.4, used by minimatch
//! 10.2.6). Both carry the step, length, depth and rewrite budgets added for
//! CVE-2026-14257; the budgets are kept so the results stay identical.
//!
//! Strings are JavaScript strings (UTF-16 code units), and numbers are `f64`.

use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

use crate::js::{self, u, JsStr};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Version {
    /// brace-expansion 2.1.8
    V2,
    /// brace-expansion 5.1.4
    V5,
}

const MAX: usize = 100_000;
const MAX_LENGTH: usize = 4_000_000;
const MAX_DEPTH: usize = 1_000;
const MAX_REWRITES: usize = 1_000;
const MAX_STEPS: i64 = 20_000_000;
const CALL_STEPS: i64 = 16;

const LB: u16 = u('{');
const RB: u16 = u('}');

// The libraries build these from `Math.random().toFixed(16)`; any value of
// that shape behaves the same, since none holds a brace, comma or "..".
const ESC_SLASH: &str = "\0SLASH0.4719385526301477\0";
const ESC_OPEN: &str = "\0OPEN0.8126730945526124\0";
const ESC_CLOSE: &str = "\0CLOSE0.2290583712044863\0";
const ESC_COMMA: &str = "\0COMMA0.6604718839205519\0";
const ESC_PERIOD: &str = "\0PERIOD0.0937164528830176\0";
const ESC_RCLOSE: &str = "\0RCLOS0.5518302964471380\0";

struct Ctx {
    v: Version,
    remaining: i64,
    rewrote: bool,
    rclose: JsStr,
    close: JsStr,
}

struct M {
    end: usize,
    pre: JsStr,
    body: JsStr,
    post: JsStr,
    unmatched: bool,
}

fn index_of(s: &[u16], c: u16, from: isize) -> isize {
    let from = from.max(0) as usize;
    if from >= s.len() {
        return -1;
    }
    s[from..].iter().position(|&x| x == c).map_or(-1, |p| (p + from) as isize)
}

/// `balanced.range('{', '}', str)`.
fn range(v: Version, s: &[u16]) -> Option<(usize, usize)> {
    let mut ai = index_of(s, LB, 0);
    let mut bi = index_of(s, RB, ai + 1);
    let mut i = ai;
    let mut result = None;
    if ai >= 0 && bi > 0 {
        let mut begs: Vec<isize> = Vec::new();
        let mut left = s.len() as isize;
        let mut right: Option<isize> = None;
        while i >= 0 && result.is_none() {
            if i == ai {
                begs.push(i);
                ai = index_of(s, LB, i + 1);
            } else if begs.len() == 1 {
                result = begs.pop().map(|r| (r, bi));
            } else {
                if let Some(beg) = begs.pop() {
                    if beg < left {
                        left = beg;
                        right = Some(bi);
                    }
                }
                bi = index_of(s, RB, i + 1);
            }
            i = if ai < bi && ai >= 0 { ai } else { bi };
        }
        if !begs.is_empty() {
            // balanced-match 1.0.2 has no `right !== undefined` guard, but
            // `right` is always set once the loop has popped twice.
            let _ = v;
            if let Some(r) = right {
                result = Some((left, r));
            }
        }
    }
    result.map(|(a, b)| (a as usize, b as usize))
}

fn balanced_with_budget(cx: &mut Ctx, s: &[u16], masked: &[u16]) -> Option<M> {
    if cx.remaining < 0 {
        return None;
    }
    let r = range(cx.v, masked);
    let unmatched = match r {
        Some((a, _)) => (index_of(masked, LB, 0) as usize) < a,
        None => false,
    };
    cx.remaining -= match r {
        Some((_, b)) if !unmatched => b as i64 + 1,
        _ => s.len() as i64,
    };
    let (a, b) = r?;
    if cx.remaining < 0 {
        return None;
    }
    Some(M { end: b, pre: s[..a].to_vec(), body: s[a + 1..b].to_vec(), post: s[b + 1..].to_vec(), unmatched })
}

fn mask_unmatched_opens(cx: &mut Ctx, masked: &[u16]) -> JsStr {
    cx.remaining -= masked.len() as i64;
    let mut open = Vec::new();
    for (i, &c) in masked.iter().enumerate() {
        if c == LB {
            open.push(i);
        } else if c == RB && !open.is_empty() {
            open.pop();
        }
    }
    let mut out = masked.to_vec();
    for i in open {
        out[i] = 0;
    }
    out
}

fn is_line_terminator(c: u16) -> bool {
    matches!(c, 0x0a | 0x0d | 0x2028 | 0x2029)
}

fn comma_set_follows(cx: &mut Ctx, s: &[u16]) -> bool {
    cx.remaining -= s.len() as i64;
    if cx.remaining < 0 {
        return false;
    }
    let mut close = false;
    for i in (0..s.len()).rev() {
        let c = s[i];
        if c == RB {
            close = true;
        } else if is_line_terminator(c) {
            close = false;
        } else if c == u(',') && close && s.get(i + 1) != Some(&u(',')) {
            return true;
        }
    }
    false
}

fn starts_with_at(s: &[u16], t: &[u16], i: usize) -> bool {
    i <= s.len() && s[i..].starts_with(t)
}

fn has_top_level_seq(cx: &Ctx, body: &[u16]) -> bool {
    if !body.windows(2).any(|w| w == [u('.'), u('.')]) {
        return false;
    }
    let mut depth = 0i64;
    for i in 0..body.len() {
        let c = body[i];
        if c == LB {
            depth += 1;
        } else if c == RB {
            depth -= 1;
        } else if depth == 0
            && c == u('.')
            && body.get(i + 1) == Some(&u('.'))
            && i + 2 < body.len()
            && !starts_with_at(body, &cx.rclose, i + 2)
        {
            return true;
        }
    }
    false
}

fn runs_past(cx: &mut Ctx, s: &[u16]) -> isize {
    let limit = (s.len() as i64).min(cx.remaining + 1);
    let mut depth = 0i64;
    let mut separated = false;
    let mut i = 0i64;
    while i < limit {
        let k = i as usize;
        let c = s[k];
        if c == LB {
            depth += 1;
        } else if c == RB {
            if depth > 0 {
                depth -= 1;
            } else if separated {
                cx.remaining -= i + 1;
                return k as isize;
            }
        } else if depth == 0
            && (c == u(',')
                || (c == u('.')
                    && s.get(k + 1) == Some(&u('.'))
                    && s.get(k + 2) != Some(&RB)
                    && !starts_with_at(s, &cx.rclose, k + 2)))
        {
            separated = true;
        }
        i += 1;
    }
    cx.remaining -= s.len() as i64;
    -1
}

fn split_on(s: &[u16], sep: &[u16]) -> Vec<JsStr> {
    let mut out = Vec::new();
    let mut last = 0;
    let mut i = 0;
    while i + sep.len() <= s.len() {
        if &s[i..i + sep.len()] == sep {
            out.push(s[last..i].to_vec());
            i += sep.len();
            last = i;
        } else {
            i += 1;
        }
    }
    out.push(s[last..].to_vec());
    out
}

fn parse_comma_parts(cx: &mut Ctx, s: &[u16]) -> Option<Vec<JsStr>> {
    let mut parts = Vec::new();
    let mut carry: JsStr = Vec::new();
    let mut s = s.to_vec();
    loop {
        let m = balanced_with_budget(cx, &s, &s);
        if cx.remaining < 0 {
            return None;
        }
        let Some(m) = m else {
            let mut tail = split_on(&s, &[u(',')]);
            tail[0] = js::cat(&[&carry, &tail[0]]);
            parts.extend(tail);
            return Some(parts);
        };
        let mut p = split_on(&m.pre, &[u(',')]);
        p[0] = js::cat(&[&carry, &p[0]]);
        let last = p.len() - 1;
        p[last] = js::cat(&[&p[last], &[LB], &m.body, &[RB]]);
        if m.post.is_empty() {
            parts.extend(p);
            return Some(parts);
        }
        carry = p.pop().unwrap_or_default();
        parts.extend(p);
        s = m.post;
    }
}

fn combine(cx: &mut Ctx, acc: &[JsStr], pre: &[u16], values: &[JsStr], drop_empties: bool) -> Vec<JsStr> {
    let mut out = Vec::new();
    let mut length = 0usize;
    'outer: for a in acc {
        let prefix = js::cat(&[a, pre]);
        for v in values {
            if drop_empties && prefix.is_empty() && v.is_empty() {
                continue;
            }
            if out.len() >= MAX {
                break 'outer;
            }
            let expansion = js::cat(&[&prefix, v]);
            if length + expansion.len() > MAX_LENGTH {
                break 'outer;
            }
            length += expansion.len();
            out.push(expansion);
        }
    }
    cx.remaining -= out.len() as i64;
    out
}

fn is_digits(s: &[u16]) -> bool {
    !s.is_empty() && s.iter().all(|&c| (u('0')..=u('9')).contains(&c))
}

/// `-?\d+`
fn is_int(s: &[u16]) -> bool {
    is_digits(s.strip_prefix(&[u('-')]).unwrap_or(s))
}

fn is_letter(c: u16) -> bool {
    c < 128 && (c as u8).is_ascii_alphabetic()
}

/// `/^-?\d+\.\.-?\d+(?:\.\.-?\d+)?$/` and `/^[a-zA-Z]\.\.[a-zA-Z](?:\.\.-?\d+)?$/`.
fn sequence_kind(body: &[u16]) -> (bool, bool) {
    let n = split_on(body, &[u('.'), u('.')]);
    if n.len() != 2 && n.len() != 3 {
        return (false, false);
    }
    let incr_ok = n.len() == 2 || is_int(&n[2]);
    let numeric = incr_ok && is_int(&n[0]) && is_int(&n[1]);
    let alpha = incr_ok && n[0].len() == 1 && n[1].len() == 1 && is_letter(n[0][0]) && is_letter(n[1][0]);
    (numeric, alpha)
}

fn numeric(s: &[u16]) -> f64 {
    if is_int(s) {
        js::to_string(s).parse::<f64>().unwrap_or(f64::NAN)
    } else {
        s.first().map_or(f64::NAN, |&c| c as f64)
    }
}

/// `/^-?0\d/`
fn is_padded(s: &[u16]) -> bool {
    let s = s.strip_prefix(&[u('-')]).unwrap_or(s);
    s.len() >= 2 && s[0] == u('0') && (u('0')..=u('9')).contains(&s[1])
}

/// `String(n)` for the numbers a sequence produces.
pub(crate) fn js_number(n: f64) -> String {
    if n.is_nan() {
        return "NaN".into();
    }
    if n.is_infinite() {
        return if n > 0.0 { "Infinity".into() } else { "-Infinity".into() };
    }
    if n == 0.0 {
        return "0".into();
    }
    if n.abs() < 1e21 {
        return alloc::format!("{n}");
    }
    let e = alloc::format!("{n:e}");
    match e.split_once('e') {
        Some((m, x)) if !x.starts_with('-') => alloc::format!("{m}e+{x}"),
        _ => e,
    }
}

fn expand_sequence(cx: &mut Ctx, body: &[u16], alpha: bool) -> Option<Vec<JsStr>> {
    let n = split_on(body, &[u('.'), u('.')]);
    let mut out = Vec::new();
    let x = numeric(&n[0]);
    let y = numeric(&n[1]);
    let width = n[0].len().max(n[1].len());
    let mut incr = if n.len() == 3 { numeric(&n[2]).abs().max(1.0) } else { 1.0 };
    let reverse = y < x;
    if reverse {
        incr = -incr;
    }
    let pad = match cx.v {
        Version::V2 => n.iter().any(|e| is_padded(e)),
        Version::V5 => is_padded(&n[0]) || is_padded(&n[1]),
    };
    let cost = if pad { width as i64 } else { 1 };
    let mut length = 0usize;
    let mut i = x;
    while (if reverse { i >= y } else { i <= y }) && out.len() < MAX {
        cx.remaining -= cost;
        if cx.remaining < 0 {
            return None;
        }
        let c: JsStr = if alpha {
            let unit = (i as i64).rem_euclid(65536) as u16;
            if unit == u('\\') {
                Vec::new()
            } else {
                vec![unit]
            }
        } else {
            let mut c = js::w(&js_number(i));
            if pad {
                let need = width as isize - c.len() as isize;
                if need > 0 {
                    let z = js::repeat(&[u('0')], need as usize);
                    c = if i < 0.0 { js::cat(&[&[u('-')], &z, &c[1..]]) } else { js::cat(&[&z, &c]) };
                }
            }
            c
        };
        if length + c.len() > MAX_LENGTH {
            break;
        }
        length += c.len();
        out.push(c);
        i += incr;
    }
    Some(out)
}

fn ends_with_dollar(s: &[u16]) -> bool {
    s.last() == Some(&u('$'))
}

fn embrace(s: &[u16]) -> JsStr {
    js::cat(&[&[LB], s, &[RB]])
}

fn expand(cx: &mut Ctx, s: &[u16], depth: usize, mut is_top: bool) -> Vec<JsStr> {
    cx.remaining -= CALL_STEPS;
    if depth > MAX_DEPTH {
        return vec![s.to_vec()];
    }
    let v5 = cx.v == Version::V5;
    let mut s = s.to_vec();
    let mut acc: Vec<JsStr> = vec![Vec::new()];
    let mut rewrites = 0usize;
    let mut drop_empties = false;
    let mut first_group = true;
    let mut masked = s.clone();
    let mut no_comma_set = false;
    let mut no_runs_past = false;
    let mut pending: JsStr = Vec::new();
    loop {
        let Some(m) = balanced_with_budget(cx, &s, &masked) else {
            let tail = js::cat(&[&pending, &s]);
            return combine(cx, &acc, &tail, &[Vec::new()], drop_empties);
        };
        if m.unmatched {
            masked = mask_unmatched_opens(cx, &masked);
        }
        let pre = js::cat(&[&pending, &m.pre]);
        let whole = js::cat(&[&pre, &[LB], &m.body, &[RB]]);
        let literal = |cx: &mut Ctx, acc: &[JsStr], drop: bool| {
            let t = js::cat(&[&pre, &[LB], &m.body, &[RB], &m.post]);
            combine(cx, acc, &t, &[Vec::new()], drop)
        };
        if ends_with_dollar(&m.pre) {
            pending.clear();
            acc = combine(cx, &acc, &whole, &[Vec::new()], drop_empties && m.post.is_empty());
            first_group = false;
            if m.post.is_empty() {
                break;
            }
            s = m.post.clone();
            masked = masked[m.end + 1..].to_vec();
            continue;
        }
        let (is_numeric, is_alpha) = sequence_kind(&m.body);
        let is_sequence = is_numeric || is_alpha;
        let is_options = m.body.contains(&u(','));
        if !is_sequence && !is_options {
            if !v5 {
                // {a},b}
                if rewrites < MAX_REWRITES && comma_set_follows(cx, &m.post) {
                    rewrites += 1;
                    s = js::cat(&[&m.pre, &[LB], &m.body, &cx.close, &m.post]);
                    masked = js::cat(&[&masked[..m.end], &cx.close, &masked[m.end + 1..]]);
                    is_top = true;
                    continue;
                }
                return literal(cx, &acc, drop_empties);
            }
            if !m.post.is_empty() && !has_top_level_seq(cx, &m.body) {
                if !no_comma_set && rewrites < MAX_REWRITES {
                    if comma_set_follows(cx, &m.post) {
                        rewrites += 1;
                        cx.rewrote = true;
                        s = js::cat(&[&m.pre, &[LB], &m.body, &cx.rclose, &m.post]);
                        masked = js::cat(&[&masked[..m.end], &cx.rclose, &masked[m.end + 1..]]);
                        is_top = true;
                        continue;
                    }
                    if cx.remaining < 0 {
                        return literal(cx, &acc, drop_empties);
                    }
                    no_comma_set = true;
                }
                if !no_runs_past {
                    let past = runs_past(cx, &m.post);
                    if cx.remaining < 0 {
                        return literal(cx, &acc, drop_empties);
                    }
                    if past >= 0 {
                        let past = past as usize;
                        first_group = false;
                        pending = js::cat(&[&whole, &m.post[..past + 1]]);
                        s = m.post[past + 1..].to_vec();
                        masked = masked[m.end + 1 + past + 1..].to_vec();
                        continue;
                    }
                    no_runs_past = true;
                }
            }
            first_group = false;
            pending = whole.clone();
            s = m.post.clone();
            masked = masked[m.end + 1..].to_vec();
            continue;
        }
        pending.clear();
        if first_group {
            drop_empties = is_top && !is_sequence;
            first_group = false;
        }
        let values: Vec<JsStr>;
        if is_sequence {
            match expand_sequence(cx, &m.body, is_alpha) {
                Some(v) => values = v,
                None => return literal(cx, &acc, drop_empties),
            }
        } else {
            let Some(mut n) = parse_comma_parts(cx, &m.body) else {
                return literal(cx, &acc, drop_empties);
            };
            if n.len() == 1 {
                n = expand(cx, &n[0], depth + 1, false).iter().map(|x| embrace(x)).collect();
                if cx.remaining < 0 {
                    return literal(cx, &acc, drop_empties);
                }
                if n.len() == 1 {
                    let t = js::cat(&[&pre, &n[0]]);
                    let next = combine(cx, &acc, &t, &[Vec::new()], drop_empties && m.post.is_empty());
                    if cx.remaining < 0 {
                        return literal(cx, &acc, drop_empties);
                    }
                    acc = next;
                    if m.post.is_empty() {
                        break;
                    }
                    s = m.post.clone();
                    masked = masked[m.end + 1..].to_vec();
                    continue;
                }
            }
            let drops_empties =
                drop_empties && m.post.is_empty() && pre.is_empty() && acc.iter().all(|a| a.is_empty());
            let mut vals = Vec::new();
            let mut vals_len = 0usize;
            'outer: for part in &n {
                let expanded = expand(cx, part, depth + 1, false);
                if cx.remaining < 0 {
                    return literal(cx, &acc, drop_empties);
                }
                for v in expanded {
                    if drops_empties && v.is_empty() {
                        continue;
                    }
                    if vals.len() >= MAX || vals_len + v.len() > MAX_LENGTH {
                        break 'outer;
                    }
                    vals_len += v.len();
                    vals.push(v);
                }
            }
            values = vals;
        }
        let next = combine(cx, &acc, &pre, &values, drop_empties && m.post.is_empty());
        if cx.remaining < 0 {
            return literal(cx, &acc, drop_empties);
        }
        acc = next;
        if m.post.is_empty() {
            break;
        }
        s = m.post.clone();
        masked = masked[m.end + 1..].to_vec();
    }
    acc
}

fn replace_all(s: &[u16], from: &[u16], to: &[u16]) -> JsStr {
    let parts = split_on(s, from);
    let mut out = Vec::new();
    for (i, p) in parts.iter().enumerate() {
        if i > 0 {
            out.extend_from_slice(to);
        }
        out.extend_from_slice(p);
    }
    out
}

/// `expand(str)` / `expandTop(str)`.
pub fn expand_top(v: Version, s: &[u16]) -> Vec<JsStr> {
    if s.is_empty() {
        return Vec::new();
    }
    let mut s = s.to_vec();
    if s.starts_with(&[LB, RB]) {
        s = js::cat(&[&js::w("\\{\\}"), &s[2..]]);
    }
    let esc = [
        (js::w("\\\\"), js::w(ESC_SLASH)),
        (js::w("\\{"), js::w(ESC_OPEN)),
        (js::w("\\}"), js::w(ESC_CLOSE)),
        (js::w("\\,"), js::w(ESC_COMMA)),
        (js::w("\\."), js::w(ESC_PERIOD)),
    ];
    let mut escaped = s.clone();
    for (from, to) in &esc {
        escaped = replace_all(&escaped, from, to);
    }
    let mut cx = Ctx { v, remaining: MAX_STEPS, rewrote: false, rclose: js::w(ESC_RCLOSE), close: js::w(ESC_CLOSE) };
    let out = expand(&mut cx, &escaped, 0, true);
    if v == Version::V5 && escaped == s && !cx.rewrote {
        return out;
    }
    let mut back: Vec<(JsStr, JsStr)> = vec![
        (js::w(ESC_SLASH), js::w("\\")),
        (js::w(ESC_OPEN), js::w("{")),
        (js::w(ESC_CLOSE), js::w("}")),
    ];
    if v == Version::V5 {
        back.push((js::w(ESC_RCLOSE), js::w("}")));
    }
    back.push((js::w(ESC_COMMA), js::w(",")));
    back.push((js::w(ESC_PERIOD), js::w(".")));
    out.into_iter()
        .map(|mut x| {
            for (from, to) in &back {
                x = replace_all(&x, from, to);
            }
            x
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ex(v: Version, s: &str) -> Vec<String> {
        expand_top(v, &js::w(s)).iter().map(|x| js::to_string(x)).collect()
    }

    #[test]
    fn basics() {
        for v in [Version::V2, Version::V5] {
            assert_eq!(ex(v, "a{b,c}d"), ["abd", "acd"]);
            assert_eq!(ex(v, "{1..3}"), ["1", "2", "3"]);
            assert_eq!(ex(v, "{01..3}"), ["01", "02", "03"]);
            assert_eq!(ex(v, "{a..e..2}"), ["a", "c", "e"]);
            assert_eq!(ex(v, "{a,{b,c}}"), ["a", "b", "c"]);
            assert_eq!(ex(v, "{,a}"), ["a"]);
            assert_eq!(ex(v, "x{,a}"), ["x", "xa"]);
            assert_eq!(ex(v, "{a}"), ["{a}"]);
            assert_eq!(ex(v, "a{},b}c"), ["a}c", "abc"]);
            assert_eq!(ex(v, "{}"), ["{}"]);
        }
    }
}
