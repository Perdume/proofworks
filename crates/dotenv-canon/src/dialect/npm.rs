//! npm `dotenv` 18.0.10: `dotenv.config()` (the default, regex-based `parse`; the opt-in
//! `fast` parser is not modelled).
//!
//! `parse` normalises `\r\n?` to `\n`, then runs the `LINE` regular expression below (flags
//! `mg`) over the whole file. Each match gives a key and a raw value; the value is trimmed,
//! surrounding quotes are removed by a second regular expression, and in values that started
//! with `"` the two-character sequences `\n` and `\r` become newline and carriage return.
//! Nothing is ever an error: text that does not match is skipped. There is no variable
//! expansion (that is the separate `dotenv-expand` package). Keys are assigned to a plain
//! object, so a key named `__proto__` is silently dropped.

use alloc::collections::BTreeMap;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

use super::Loaded;
use super::re::{Flavor, Regex, Scratch};
use super::tables::{js_is_line_terminator, js_is_space};

/// Verbatim from dotenv 18.0.10 `dist/index.cjs`.
pub(crate) const LINE: &str = r#"(?:^|^)\s*(?:export\s+)?([\w.-]+)(?:\s*=\s*?|:\s+?)(\s*'(?:\\'|[^'])*'|\s*"(?:\\"|[^"])*"|\s*`(?:\\`|[^`])*`|[^#\r\n]+)?\s*(?:#.*)?(?:$|$)"#;

fn js_trim(s: &[char]) -> &[char] {
    let mut a = 0;
    let mut b = s.len();
    while a < b && js_is_space(s[a]) {
        a += 1;
    }
    while b > a && js_is_space(s[b - 1]) {
        b -= 1;
    }
    &s[a..b]
}

/// `value.replace(/^(['"`])([\s\S]*)\1$/mg, '$2')`
fn strip_quotes(v: &[char]) -> Vec<char> {
    let n = v.len();
    let line_start = |i: usize| i == 0 || js_is_line_terminator(v[i - 1]);
    let line_end = |i: usize| i == n || js_is_line_terminator(v[i]);
    let mut out = Vec::with_capacity(n);
    let mut last = 0;
    let mut s = 0;
    while s < n {
        if line_start(s) && matches!(v[s], '\'' | '"' | '`') {
            // greedy [\s\S]* then backtrack to the last matching quote followed by a line end
            if let Some(p) = (s + 1..n).rev().find(|&p| v[p] == v[s] && line_end(p + 1)) {
                out.extend_from_slice(&v[last..s]);
                out.extend_from_slice(&v[s + 1..p]);
                last = p + 1;
                s = p + 1;
                continue;
            }
        }
        s += 1;
    }
    out.extend_from_slice(&v[last..]);
    out
}

fn replace_all(v: &[char], from: [char; 2], to: char) -> Vec<char> {
    let mut out = Vec::with_capacity(v.len());
    let mut i = 0;
    while i < v.len() {
        if v[i] == from[0] && v.get(i + 1) == Some(&from[1]) {
            out.push(to);
            i += 2;
        } else {
            out.push(v[i]);
            i += 1;
        }
    }
    out
}

pub(super) fn compile() -> Regex {
    Regex::new(LINE, Flavor::JsMultiline)
}

pub(super) fn load(re: &Regex, sc: &mut Scratch, text: &str) -> Loaded {
    // t.replace(/\r\n?/mg, '\n')
    let mut t: Vec<char> = Vec::with_capacity(text.len());
    let mut it = text.chars().peekable();
    while let Some(c) = it.next() {
        if c == '\r' {
            if it.peek() == Some(&'\n') {
                it.next();
            }
            t.push('\n');
        } else {
            t.push(c);
        }
    }
    let mut caps = vec![None; re.slots()];
    let mut vars = BTreeMap::new();
    let mut last_index = 0;
    while last_index <= t.len() && re.find_from(&t, last_index, &mut caps, sc) {
        let end = caps[1].unwrap();
        let key: String = t[caps[2].unwrap()..caps[3].unwrap()].iter().collect();
        let raw: &[char] = match (caps[4], caps[5]) {
            (Some(a), Some(b)) => &t[a..b],
            _ => &[],
        };
        let trimmed = js_trim(raw);
        let first = trimmed.first().copied();
        let mut value = strip_quotes(trimmed);
        if first == Some('"') {
            value = replace_all(&value, ['\\', 'n'], '\n');
            value = replace_all(&value, ['\\', 'r'], '\r');
        }
        if key != "__proto__" {
            vars.insert(key, value.into_iter().collect());
        }
        // the pattern cannot match the empty string, so lastIndex always advances
        last_index = end;
    }
    Loaded { vars, error: None }
}
