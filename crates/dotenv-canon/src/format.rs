//! The canonical formatter: rewrite a `.env` file in the portable grammar so that all six
//! loaders read what the source meant.
//!
//! The variables come from the loaders, not from a guess: by default the six models must
//! agree on the source file (otherwise the formatter reports where they split and stops),
//! and `from` picks one loader's reading instead. Keys keep their order of first
//! appearance; full-line comments and blank lines stay where they were; an inline comment
//! stays on its line when the grammar allows it there and otherwise moves to the line above.
//! The output is checked before it is returned: it must parse, and all six models must read
//! exactly the chosen variables from it.

use alloc::collections::{BTreeMap, BTreeSet};
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use crate::canon::{
    RESERVED_KEY, is_bare_char, is_comment_char, is_dq_char, is_key_char, is_key_start, is_sq_char, parse,
    python_interpolates,
};
use crate::dialect::{Dialect, Loaded, Loader};

/// Why a value has no spelling in the portable grammar.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Unrepresentable(pub String);

/// Can `v` be written unquoted?
pub fn bare_ok(v: &str) -> bool {
    let mut cs = v.chars();
    match cs.next() {
        None => true,
        Some('`') => false,
        Some(c) => is_bare_char(c) && cs.all(is_bare_char),
    }
}

/// What stops `v` from being written in single quotes, if anything.
pub fn single_quote_blocker(v: &str) -> Option<String> {
    let cs: Vec<char> = v.chars().collect();
    for (i, &c) in cs.iter().enumerate() {
        if c == '\\' {
            match cs.get(i + 1) {
                None => return Some("a backslash at the end".to_string()),
                Some(&n) if !is_sq_char(n) => return Some(format!("a backslash before {n:?}")),
                _ => {}
            }
        } else if c == '\'' {
            return Some("a single quote".to_string());
        } else if !is_sq_char(c) {
            return Some(format!("the control character {c:?}"));
        }
    }
    python_interpolates(&cs).map(|_| "`${...}`, which python-dotenv expands inside single quotes".to_string())
}

/// What stops `v` from being written in double quotes, if anything.
pub fn double_quote_blocker(v: &str) -> Option<String> {
    v.chars().find(|&c| !is_dq_char(c)).map(|c| match c {
        '"' => "a double quote".to_string(),
        '$' => "a `$`".to_string(),
        '\\' => "a backslash".to_string(),
        c => format!("the control character {c:?}"),
    })
}

fn double(v: &str) -> String {
    let mut s = String::from("\"");
    for c in v.chars() {
        if c == '\n' {
            s.push_str("\\n");
        } else {
            s.push(c);
        }
    }
    s.push('"');
    s
}

/// The canonical spelling of a value: unquoted if possible; double quotes with `\n` for a
/// value with line breaks; else single quotes; else double quotes.
pub fn quote(v: &str) -> Result<String, Unrepresentable> {
    if bare_ok(v) {
        return Ok(v.to_string());
    }
    let sq = single_quote_blocker(v);
    let dq = double_quote_blocker(v);
    if dq.is_none() && v.contains('\n') {
        return Ok(double(v));
    }
    match (sq, dq) {
        (None, _) => Ok(format!("'{v}'")),
        (_, None) => Ok(double(v)),
        (Some(s), Some(d)) => Err(Unrepresentable(format!("it cannot be single-quoted ({s}) or double-quoted ({d})"))),
    }
}

/// Is `k` a key of the portable grammar?
pub fn key_ok(k: &str) -> bool {
    let mut cs = k.chars();
    matches!(cs.next(), Some(c) if is_key_start(c)) && cs.all(is_key_char) && k != RESERVED_KEY
}

/// One key the loaders read differently.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Split {
    pub key: String,
    /// Per loader, in [`Dialect::ALL`] order: the value, or None if it does not set the key.
    pub values: [Option<String>; 6],
}

/// Where the six readings of a file differ.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Disagreement {
    /// Per loader: its error, if it reported one, or the limit its model stopped at
    /// ([`is_model_limit`](crate::dialect::is_model_limit)).
    pub errors: [Option<&'static str>; 6],
    /// The keys that the loaders read differently. A loader whose model stopped at a limit
    /// has no reading and is not compared: its place in [`Split::values`] is `None`, as
    /// for a loader that was not asked about.
    pub keys: Vec<Split>,
}

impl Disagreement {
    pub fn is_empty(&self) -> bool {
        self.keys.is_empty() && self.errors.iter().all(Option::is_none)
    }
}

/// Compare the readings of the loaders in `among` (all six if empty).
pub fn disagreement(loads: &[Loaded; 6], among: &[Dialect]) -> Disagreement {
    let pick: Vec<usize> = if among.is_empty() {
        (0..6).collect()
    } else {
        Dialect::ALL.iter().enumerate().filter(|(_, d)| among.contains(d)).map(|(i, _)| i).collect()
    };
    let mut out = Disagreement::default();
    for &i in &pick {
        out.errors[i] = loads[i].error;
    }
    // a load that stopped at a limit of the model is no reading: "sets nothing" would be a
    // claim about a loader that was not followed
    let pick: Vec<usize> = pick.into_iter().filter(|&i| !loads[i].beyond_model()).collect();
    let keys: BTreeSet<&String> = pick.iter().flat_map(|&i| loads[i].vars.keys()).collect();
    for k in keys {
        let values: [Option<String>; 6] = core::array::from_fn(|i| loads[i].vars.get(k).cloned());
        let first = &values[pick[0]];
        if pick.iter().any(|&i| values[i] != *first) {
            let mut values = values;
            for (i, v) in values.iter_mut().enumerate() {
                if !pick.contains(&i) {
                    *v = None;
                }
            }
            out.keys.push(Split { key: k.clone(), values });
        }
    }
    out
}

/// Why a file could not be formatted.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FormatError {
    /// The loaders read the source differently; pick one with `from`.
    Disagree(Disagreement),
    /// The chosen loader fails on the source.
    LoaderFails(Dialect, &'static str),
    /// A key outside the portable grammar.
    BadKey(String),
    /// A value with no portable spelling.
    Unrepresentable { key: String, reason: String },
    /// The output failed its own check (a bug in this crate; please report it).
    SelfCheck(String),
}

/// A formatted file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Formatted {
    pub text: String,
    /// What the formatter dropped or moved, one note per line of the source it concerns.
    pub notes: Vec<(usize, String)>,
}

enum Item {
    Blank,
    Comment(String),
    Key { key: String, comment: Option<String>, line: usize },
    Other(usize),
}

fn is_ws(c: char) -> bool {
    matches!(c, ' ' | '\t' | '\u{b}' | '\u{c}' | '\u{feff}' | '\u{a0}')
}

/// A lenient, loader-neutral reading of the source's layout: which lines are blank, which
/// are comments, and where each key is defined. It decides nothing about values.
fn layout(text: &str) -> Vec<Item> {
    let mut items = Vec::new();
    let mut open: Option<(char, usize)> = None; // inside a multi-line quoted value
    let lines: Vec<&str> = text.split('\n').collect();
    for (n, &raw) in lines.iter().enumerate() {
        let line_no = n + 1;
        let line = raw.strip_suffix('\r').unwrap_or(raw);
        if let Some((q, item)) = open {
            if let Some(end) = closing(line, 0, q) {
                open = None;
                if let Some(c) = trailing_comment(&line[end + 1..]) {
                    if let Item::Key { comment, .. } = &mut items[item] {
                        *comment = Some(c);
                    }
                }
            }
            continue;
        }
        let t = line.trim_start_matches(is_ws);
        if t.is_empty() {
            if n + 1 < lines.len() {
                items.push(Item::Blank);
            }
            continue;
        }
        if let Some(c) = t.strip_prefix('#') {
            items.push(Item::Comment(c.to_string()));
            continue;
        }
        let mut rest = t;
        if let Some(r) = rest.strip_prefix("export") {
            if r.starts_with(is_ws) {
                let r2 = r.trim_start_matches(is_ws);
                if !r2.starts_with('=') {
                    rest = r2;
                }
            }
        }
        let key_end = rest.find(|c: char| c == '=' || c == ':' || is_ws(c)).unwrap_or(rest.len());
        let key = &rest[..key_end];
        let after = rest[key_end..].trim_start_matches(is_ws);
        let value = match after.strip_prefix('=').or_else(|| after.strip_prefix(':')) {
            Some(v) if !key.is_empty() => v.trim_start_matches(is_ws),
            _ => {
                items.push(Item::Other(line_no));
                continue;
            }
        };
        let mut comment = None;
        match value.chars().next() {
            Some(q @ ('\'' | '"' | '`')) => match closing(value, 1, q) {
                Some(end) => comment = trailing_comment(&value[end + 1..]),
                None => open = Some((q, items.len())),
            },
            _ => {
                let mut prev_ws = false;
                for (i, c) in value.char_indices() {
                    if c == '#' && prev_ws {
                        comment = Some(value[i + 1..].to_string());
                        break;
                    }
                    prev_ws = is_ws(c);
                }
            }
        }
        items.push(Item::Key { key: key.to_string(), comment, line: line_no });
    }
    items
}

/// Byte index of the closing quote `q` in `s`, searching from byte `from`.
fn closing(s: &str, from: usize, q: char) -> Option<usize> {
    let mut escaped = false;
    for (i, c) in s[from..].char_indices() {
        if c == q && !(escaped && q == '"') {
            return Some(from + i);
        }
        escaped = c == '\\' && !escaped;
    }
    None
}

fn trailing_comment(s: &str) -> Option<String> {
    s.trim_start_matches(is_ws).strip_prefix('#').map(|c| c.to_string())
}

/// Comment text kept to what a comment line may hold.
fn comment_text(c: &str) -> String {
    c.chars().filter(|&ch| is_comment_char(ch)).collect()
}

/// Can `c` (the text after `#`) follow a value as ` #c`?
fn inline_comment_ok(c: &str) -> bool {
    let mut prev = '#';
    for ch in c.chars() {
        if !is_comment_char(ch) || (ch == '#' && matches!(prev, ' ' | '\t' | '\u{a0}')) {
            return false;
        }
        prev = ch;
    }
    true
}

/// Format `text`. With `from`, use that loader's reading; otherwise the six must agree.
pub fn format(loader: &mut Loader, text: &str, from: Option<Dialect>) -> Result<Formatted, FormatError> {
    let loads = loader.load_all(text);
    let vars: BTreeMap<String, String> = match from {
        Some(d) => {
            let l = &loads[Dialect::ALL.iter().position(|&x| x == d).unwrap_or(0)];
            if let Some(e) = l.error {
                return Err(FormatError::LoaderFails(d, e));
            }
            l.vars.clone()
        }
        None => {
            let dis = disagreement(&loads, &[]);
            if !dis.is_empty() {
                return Err(FormatError::Disagree(dis));
            }
            loads[0].vars.clone()
        }
    };
    let mut spelled: BTreeMap<&str, String> = BTreeMap::new();
    for (k, v) in &vars {
        if !key_ok(k) {
            return Err(FormatError::BadKey(k.clone()));
        }
        let q = quote(v).map_err(|u| FormatError::Unrepresentable { key: k.clone(), reason: u.0 })?;
        spelled.insert(k, q);
    }

    let mut out = String::new();
    let mut notes = Vec::new();
    let mut done: BTreeSet<&str> = BTreeSet::new();
    let mut blank = false; // the last line written is blank (or nothing is written yet)
    let mut started = false;
    for item in layout(text) {
        match item {
            Item::Blank => {
                if started && !blank {
                    out.push('\n');
                    blank = true;
                }
            }
            Item::Comment(c) => {
                out.push('#');
                out.push_str(&comment_text(&c));
                out.push('\n');
                blank = false;
                started = true;
            }
            Item::Key { key, comment, line } => {
                let Some((k, v)) = spelled.get_key_value(key.as_str()) else {
                    notes.push((line, format!("`{key}` is not set by the loaders; line dropped")));
                    continue;
                };
                if !done.insert(k) {
                    notes.push((line, format!("`{key}` is defined again; merged into its first definition")));
                    if let Some(c) = comment {
                        out.push('#');
                        out.push_str(&comment_text(&c));
                        out.push('\n');
                        blank = false;
                        started = true;
                    }
                    continue;
                }
                let mut tail = String::new();
                if let Some(c) = comment {
                    if inline_comment_ok(&c) {
                        tail = format!(" #{c}");
                    } else {
                        notes.push((line, "inline comment moved to the line above".to_string()));
                        out.push('#');
                        out.push_str(&comment_text(&c));
                        out.push('\n');
                    }
                }
                out.push_str(k);
                out.push('=');
                // `KEY= #...` reads differently (rule V09): an empty value with a comment is quoted
                out.push_str(if v.is_empty() && !tail.is_empty() { "''" } else { v });
                out.push_str(&tail);
                out.push('\n');
                blank = false;
                started = true;
            }
            Item::Other(line) => notes.push((line, "not a variable definition; line dropped".to_string())),
        }
    }
    let missing: Vec<&str> = spelled.keys().copied().filter(|k| !done.contains(k)).collect();
    for k in missing {
        out.push_str(k);
        out.push('=');
        out.push_str(&spelled[k]);
        out.push('\n');
    }
    while out.ends_with("\n\n") {
        out.pop();
    }

    // the output must be canonical and read as `vars` by every loader
    match parse(&out) {
        Ok(doc) if doc.to_map() == vars => {}
        Ok(_) => return Err(FormatError::SelfCheck("the output parses to other variables".to_string())),
        Err(v) => return Err(FormatError::SelfCheck(format!("the output is rejected: {v:?}"))),
    }
    for (d, l) in Dialect::ALL.iter().zip(loader.load_all(&out)) {
        if l.error.is_some() || l.vars != vars {
            return Err(FormatError::SelfCheck(format!("{} reads the output differently", d.id())));
        }
    }
    Ok(Formatted { text: out, notes })
}
