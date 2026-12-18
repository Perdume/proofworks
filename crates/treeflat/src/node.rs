//! The tree both readers build, and paths into it.
use alloc::collections::BTreeMap;
use alloc::string::{String, ToString};
use alloc::vec::Vec;
use core::fmt;

/// A JSON value, or an XML document read into the same shape (see [`crate::parse`]):
/// an element without attributes or children is its text, otherwise an object
/// with `@attribute` keys, child elements by name and `#text`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Node {
    Null,
    Bool(bool),
    /// A JSON number exactly as written (`00123`, `1e999`, `0.1000` and
    /// `12345678901234567890` stay as they are). [`num_kind`] tells its form.
    Num(String),
    Str(String),
    Arr(Vec<Node>),
    /// Keys in document order. A JSON key may repeat; [`Node::entries`]
    /// gives each key once, the way JSON readers keep it (last value, first place).
    Obj(Vec<(String, Node)>),
}

/// The form of a JSON number as written.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NumKind {
    /// Digits only, with an optional `-`: `42`, `-0`, `00123`.
    Integer,
    /// With a decimal point and no exponent: `0.1000`.
    Fraction,
    /// With an exponent: `1e999`, `2.5E-3`.
    Exponent,
    /// `NaN`, `Infinity`, `-Infinity` (not JSON, read anyway).
    NotFinite,
}

/// The form of a number written as `raw` (a [`Node::Num`]).
pub fn num_kind(raw: &str) -> NumKind {
    if raw.bytes().any(|b| b == b'e' || b == b'E') && raw.bytes().any(|b| b.is_ascii_digit()) {
        NumKind::Exponent
    } else if raw.contains('.') {
        NumKind::Fraction
    } else if raw.bytes().any(|b| b.is_ascii_digit()) {
        NumKind::Integer
    } else {
        NumKind::NotFinite
    }
}

impl Node {
    /// Each key once, in the place it first appears, with the value it was
    /// given last (what Python's `json` and JavaScript's `JSON.parse` keep).
    /// Empty for anything but an object.
    pub fn entries(&self) -> Vec<(&str, &Node)> {
        let Node::Obj(pairs) = self else { return Vec::new() };
        let mut out: Vec<(&str, &Node)> = Vec::with_capacity(pairs.len());
        if pairs.len() <= 8 {
            for (k, v) in pairs {
                match out.iter_mut().find(|e| e.0 == k.as_str()) {
                    Some(e) => e.1 = v,
                    None => out.push((k.as_str(), v)),
                }
            }
        } else {
            let mut at: BTreeMap<&str, usize> = BTreeMap::new();
            for (k, v) in pairs {
                match at.get(k.as_str()) {
                    Some(&i) => out[i].1 = v,
                    None => {
                        at.insert(k.as_str(), out.len());
                        out.push((k.as_str(), v));
                    }
                }
            }
        }
        out
    }

    /// The value of `key` (the last one when it repeats).
    pub fn get(&self, key: &str) -> Option<&Node> {
        match self {
            Node::Obj(pairs) => pairs.iter().rev().find(|(k, _)| k == key).map(|(_, v)| v),
            _ => None,
        }
    }

    /// The text of a string, number or boolean (`true`/`false`); `None`
    /// for null, arrays and objects.
    pub fn scalar_text(&self) -> Option<&str> {
        match self {
            Node::Str(s) | Node::Num(s) => Some(s),
            Node::Bool(true) => Some("true"),
            Node::Bool(false) => Some("false"),
            _ => None,
        }
    }

    pub fn is_scalar(&self) -> bool {
        !matches!(self, Node::Arr(_) | Node::Obj(_))
    }
}

/// One step of a [`Path`].
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Seg {
    Key(String),
    Index(usize),
}

/// A place in a document, written `response.body.items.item` or
/// `data[0].list`; `$` is the whole document. In a key, `\` escapes `.`,
/// `[`, `]`, `\` and a leading `$`.
#[derive(Clone, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub struct Path(pub Vec<Seg>);

impl Path {
    pub fn root() -> Path {
        Path(Vec::new())
    }

    pub fn is_root(&self) -> bool {
        self.0.is_empty()
    }

    pub fn key(&self, k: &str) -> Path {
        let mut p = self.clone();
        p.0.push(Seg::Key(k.to_string()));
        p
    }

    /// The last key of the path (`item` for `response.body.items.item`).
    pub fn last_key(&self) -> Option<&str> {
        self.0.iter().rev().find_map(|s| match s {
            Seg::Key(k) => Some(k.as_str()),
            Seg::Index(_) => None,
        })
    }

    /// Reads `$`, `a.b`, `a.b[0].c`, `a\.b`. Empty means the whole document.
    pub fn parse(s: &str) -> Result<Path, String> {
        // JSONPath habit: `$.a.b`, `$[0]`.
        let s = s
            .strip_prefix("$.")
            .or_else(|| s.strip_prefix('$').filter(|r| r.is_empty() || r.starts_with('[')))
            .unwrap_or(s);
        if s.is_empty() {
            return Ok(Path::root());
        }
        let mut segs = Vec::new();
        let mut key = String::new();
        // A key is being read (it may be empty: `a..b`).
        let mut open = true;
        let mut chars = s.chars();
        while let Some(c) = chars.next() {
            match c {
                '\\' => {
                    let Some(n) = chars.next() else { return Err("경로가 \\로 끝나요".to_string()) };
                    key.push(n);
                    open = true;
                }
                '.' => {
                    if open {
                        segs.push(Seg::Key(core::mem::take(&mut key)));
                    }
                    open = true;
                }
                '[' => {
                    if !key.is_empty() {
                        segs.push(Seg::Key(core::mem::take(&mut key)));
                    }
                    let mut digits = String::new();
                    loop {
                        match chars.next() {
                            Some(']') => break,
                            Some(d) if d.is_ascii_digit() => digits.push(d),
                            _ => return Err("경로의 [ ] 안에는 0부터 세는 번호만 쓸 수 있어요".to_string()),
                        }
                    }
                    let n = digits.parse::<usize>().map_err(|_| "경로의 [ ] 안에 번호가 없어요".to_string())?;
                    segs.push(Seg::Index(n));
                    open = false;
                }
                c => {
                    key.push(c);
                    open = true;
                }
            }
        }
        if open {
            segs.push(Seg::Key(key));
        }
        Ok(Path(segs))
    }

    /// The node at this path. A key step on an array, or an index step on
    /// an object, finds nothing.
    pub fn find<'a>(&self, root: &'a Node) -> Option<&'a Node> {
        let mut at = root;
        for s in &self.0 {
            at = match (s, at) {
                (Seg::Key(k), Node::Obj(_)) => at.get(k)?,
                (Seg::Index(i), Node::Arr(v)) => v.get(*i)?,
                _ => return None,
            };
        }
        Some(at)
    }
}

impl fmt::Display for Path {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.0.is_empty() {
            return f.write_str("$");
        }
        for (i, s) in self.0.iter().enumerate() {
            match s {
                Seg::Key(k) => {
                    if i > 0 {
                        f.write_str(".")?;
                    }
                    for (j, c) in k.chars().enumerate() {
                        if matches!(c, '.' | '[' | ']' | '\\') || (i == 0 && j == 0 && c == '$') {
                            f.write_str("\\")?;
                        }
                        write!(f, "{c}")?;
                    }
                }
                Seg::Index(n) => write!(f, "[{n}]")?,
            }
        }
        Ok(())
    }
}
