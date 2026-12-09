//! python-dotenv 1.2.4: `load_dotenv(path)` into a clean environment
//! (`dotenv/parser.py`, `dotenv/main.py`, `dotenv/variables.py`).
//!
//! The file is read with `open(path, encoding="utf-8")`, so universal newlines turn `\r\n`
//! and lone `\r` into `\n` before parsing. A line the parser cannot read is skipped (python-
//! dotenv logs a warning), never an error. Every value, single-quoted ones included, then goes
//! through POSIX-style `${NAME}` / `${NAME:-default}` interpolation against the values read so
//! far. Keys without `=` have the value `None` and are not set.

use alloc::collections::BTreeMap;
use alloc::string::String;
use alloc::vec::Vec;

use super::Loaded;
use super::tables::py_is_space;

fn ws_no_nl(c: char) -> bool {
    py_is_space(c) && c != '\r' && c != '\n'
}

struct Reader {
    s: Vec<char>,
    pos: usize,
}

struct Fail;

impl Reader {
    fn peek(&self) -> Option<char> {
        self.s.get(self.pos).copied()
    }
    fn skip_while(&mut self, f: impl Fn(char) -> bool) -> usize {
        let start = self.pos;
        while self.pos < self.s.len() && f(self.s[self.pos]) {
            self.pos += 1;
        }
        self.pos - start
    }
    fn starts_with(&self, lit: &str) -> bool {
        let mut i = self.pos;
        for c in lit.chars() {
            if self.s.get(i) != Some(&c) {
                return false;
            }
            i += 1;
        }
        true
    }
    fn text(&self, a: usize, b: usize) -> String {
        self.s[a..b].iter().collect()
    }

    /// `'((?:\\.|[^'\\])*)'` or the double-quoted twin (DOTALL): the body up to the first
    /// unescaped closing quote, or Fail.
    fn quoted(&mut self, q: char) -> Result<String, Fail> {
        let start = self.pos;
        let mut i = self.pos + 1;
        loop {
            match self.s.get(i) {
                None => return Err(Fail),
                Some('\\') if i + 1 < self.s.len() => i += 2,
                Some('\\') => return Err(Fail),
                Some(&c) if c == q => break,
                Some(_) => i += 1,
            }
        }
        let body = self.text(start + 1, i);
        self.pos = i + 1;
        Ok(body)
    }

    fn parse_value(&mut self) -> Result<String, Fail> {
        match self.peek() {
            Some('\'') => {
                let v = self.quoted('\'')?;
                Ok(decode_escapes(&v, "\\'"))
            }
            Some('"') => {
                let v = self.quoted('"')?;
                Ok(decode_escapes(&v, "\\'\"abfnrtv"))
            }
            None | Some('\n') | Some('\r') => Ok(String::new()),
            Some(_) => {
                let a = self.pos;
                self.skip_while(|c| c != '\r' && c != '\n');
                let part: Vec<char> = self.s[a..self.pos].to_vec();
                // re.sub(r"\s+#.*", "", part).rstrip()
                let mut cut = part.len();
                let mut i = 0;
                while i < part.len() {
                    if py_is_space(part[i]) {
                        let run = i;
                        while i < part.len() && py_is_space(part[i]) {
                            i += 1;
                        }
                        if i < part.len() && part[i] == '#' {
                            cut = run;
                            break;
                        }
                    } else {
                        i += 1;
                    }
                }
                let mut end = cut;
                while end > 0 && py_is_space(part[end - 1]) {
                    end -= 1;
                }
                Ok(part[..end].iter().collect())
            }
        }
    }

    /// One `parse_binding` call: Some((key, value)) for a binding with a key, None for a
    /// blank/comment/unreadable line.
    fn binding(&mut self) -> Option<(Option<String>, Option<String>)> {
        match self.try_binding() {
            Ok(b) => b,
            Err(Fail) => {
                // _rest_of_line, from wherever the failure left the position
                self.skip_while(|c| c != '\r' && c != '\n');
                if self.peek() == Some('\r') {
                    self.pos += 1;
                    if self.peek() == Some('\n') {
                        // `(?:\r|\n|\r\n)?` tries `\r` first and stops there
                    }
                } else if self.peek() == Some('\n') {
                    self.pos += 1;
                }
                None
            }
        }
    }

    fn try_binding(&mut self) -> Result<Option<(Option<String>, Option<String>)>, Fail> {
        self.skip_while(py_is_space);
        if self.pos >= self.s.len() {
            return Ok(None);
        }
        // (?:export[^\S\r\n]+)?
        if self.starts_with("export") && self.s.get(self.pos + 6).is_some_and(|&c| ws_no_nl(c)) {
            self.pos += 6;
            self.skip_while(ws_no_nl);
        }
        let key = match self.peek() {
            Some('#') => None,
            Some('\'') => {
                // '([^']+)'
                let mut i = self.pos + 1;
                while i < self.s.len() && self.s[i] != '\'' {
                    i += 1;
                }
                if i >= self.s.len() || i == self.pos + 1 {
                    return Err(Fail);
                }
                let k = self.text(self.pos + 1, i);
                self.pos = i + 1;
                Some(k)
            }
            _ => {
                // ([^=\#\s]+)
                let a = self.pos;
                if self.skip_while(|c| c != '=' && c != '#' && !py_is_space(c)) == 0 {
                    return Err(Fail);
                }
                Some(self.text(a, self.pos))
            }
        };
        self.skip_while(ws_no_nl);
        let value = if self.peek() == Some('=') {
            self.pos += 1;
            let ws = self.skip_while(ws_no_nl);
            if ws > 0 && self.peek() == Some('#') { Some(String::new()) } else { Some(self.parse_value()?) }
        } else {
            None
        };
        // _comment: (?:[^\S\r\n]*#[^\r\n]*)?
        let save = self.pos;
        self.skip_while(ws_no_nl);
        if self.peek() == Some('#') {
            self.skip_while(|c| c != '\r' && c != '\n');
        } else {
            self.pos = save;
        }
        // _end_of_line: [^\S\r\n]*(?:\r\n|\n|\r|$)
        self.skip_while(ws_no_nl);
        match self.peek() {
            None => {}
            Some('\n') => self.pos += 1,
            Some('\r') => {
                self.pos += 1;
                if self.peek() == Some('\n') {
                    self.pos += 1;
                }
            }
            Some(_) => return Err(Fail),
        }
        Ok(Some((key, value)))
    }
}

/// `decode_escapes`: replace `\` + one of `set` by its `unicode-escape` meaning.
fn decode_escapes(v: &str, set: &str) -> String {
    let mut out = String::new();
    let mut it = v.chars().peekable();
    while let Some(c) = it.next() {
        if c == '\\' {
            if let Some(&n) = it.peek() {
                if set.contains(n) {
                    it.next();
                    out.push(match n {
                        'a' => '\u{7}',
                        'b' => '\u{8}',
                        'f' => '\u{c}',
                        'n' => '\n',
                        'r' => '\r',
                        't' => '\t',
                        'v' => '\u{b}',
                        other => other,
                    });
                    continue;
                }
            }
        }
        out.push(c);
    }
    out
}

/// `resolve_variables`: `${name}` and `${name:-default}` (name `[^}:]*`, default `[^}]*`).
/// A name that is unset or None resolves to the default (or ""); a name set to "" stays "".
fn interpolate(v: &str, env: &BTreeMap<String, Option<String>>) -> String {
    let s: Vec<char> = v.chars().collect();
    let mut out = String::new();
    let mut i = 0;
    while i < s.len() {
        if s[i] == '$' && s.get(i + 1) == Some(&'{') {
            let mut j = i + 2;
            while j < s.len() && s[j] != '}' && s[j] != ':' {
                j += 1;
            }
            let name: String = s[i + 2..j].iter().collect();
            let mut default = None;
            let mut k = j;
            if s.get(k) == Some(&':') && s.get(k + 1) == Some(&'-') {
                let mut m = k + 2;
                while m < s.len() && s[m] != '}' {
                    m += 1;
                }
                if m < s.len() {
                    default = Some(s[k + 2..m].iter().collect::<String>());
                    k = m;
                }
            }
            if s.get(k) == Some(&'}') {
                let d = default.unwrap_or_default();
                let r = match env.get(&name) {
                    Some(Some(x)) => x.clone(),
                    Some(None) => String::new(),
                    None => d,
                };
                out.push_str(&r);
                i = k + 1;
                continue;
            }
        }
        out.push(s[i]);
        i += 1;
    }
    out
}

pub(super) fn load(text: &str) -> Loaded {
    // universal newlines, then the parser drops one leading BOM
    let mut s: Vec<char> = Vec::with_capacity(text.len());
    let mut it = text.chars().peekable();
    while let Some(c) = it.next() {
        if c == '\r' {
            if it.peek() == Some(&'\n') {
                it.next();
            }
            s.push('\n');
        } else {
            s.push(c);
        }
    }
    if s.first() == Some(&'\u{feff}') {
        s.remove(0);
    }
    let mut r = Reader { s, pos: 0 };
    let mut values: BTreeMap<String, Option<String>> = BTreeMap::new();
    while r.pos < r.s.len() {
        if let Some((Some(key), value)) = r.binding() {
            let resolved = value.map(|v| interpolate(&v, &values));
            values.insert(key, resolved);
        }
    }
    Loaded { vars: values.into_iter().filter_map(|(k, v)| v.map(|v| (k, v))).collect(), error: None }
}
