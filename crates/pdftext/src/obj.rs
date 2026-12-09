//! Plain PDF objects (no references), read from tokens: the dump format and
//! operator operands that are dictionaries.

use crate::lex::{Lexer, Tok};
use alloc::vec::Vec;

/// A PDF object without indirect references.
#[derive(Clone, Debug, PartialEq)]
pub enum Obj {
    /// `null` (and anything unreadable).
    Null,
    /// `true` / `false`.
    Bool(bool),
    /// A number.
    Num(f64),
    /// A string.
    Str(Vec<u8>),
    /// A name, without `/`.
    Name(Vec<u8>),
    /// An array.
    Arr(Vec<Obj>),
    /// A dictionary, in file order.
    Dict(Vec<(Vec<u8>, Obj)>),
}

/// Deepest nesting read; deeper values read as `null`.
pub const MAX_DEPTH: usize = 64;

impl Obj {
    /// The value of `key` in a dictionary.
    pub fn get(&self, key: &[u8]) -> Option<&Obj> {
        match self {
            Obj::Dict(d) => d.iter().rev().find(|(k, _)| k == key).map(|(_, v)| v),
            _ => None,
        }
    }

    /// A number.
    pub fn num(&self) -> Option<f64> {
        match self {
            Obj::Num(v) => Some(*v),
            _ => None,
        }
    }

    /// A name.
    pub fn name(&self) -> Option<&[u8]> {
        match self {
            Obj::Name(n) => Some(n),
            _ => None,
        }
    }

    /// A string.
    pub fn str(&self) -> Option<&[u8]> {
        match self {
            Obj::Str(s) => Some(s),
            _ => None,
        }
    }

    /// An array.
    pub fn arr(&self) -> Option<&[Obj]> {
        match self {
            Obj::Arr(a) => Some(a),
            _ => None,
        }
    }

    /// Numbers of an array (non-numbers dropped).
    pub fn nums(&self) -> Vec<f64> {
        self.arr()
            .map(|a| a.iter().filter_map(Obj::num).collect())
            .unwrap_or_default()
    }
}

/// Reads one object starting with `first`, pulling more tokens from `lx`.
/// Returns `None` for a closing token with no object (`]`, `>>`).
pub fn read(first: Tok<'_>, lx: &mut Lexer<'_>, depth: usize) -> Option<Obj> {
    Some(match first {
        Tok::Num(v) => Obj::Num(v),
        Tok::Str(s) => Obj::Str(s.into_owned()),
        Tok::Name(n) => Obj::Name(n.into_owned()),
        Tok::Op(b"true") => Obj::Bool(true),
        Tok::Op(b"false") => Obj::Bool(false),
        Tok::Op(_) | Tok::InlineImage(..) => Obj::Null,
        Tok::ArrClose | Tok::DictClose => return None,
        Tok::ArrOpen | Tok::DictOpen if depth >= MAX_DEPTH => {
            skip_nested(lx);
            Obj::Null
        }
        Tok::ArrOpen => {
            let mut v = Vec::new();
            while let Some(t) = lx.next() {
                if t == Tok::ArrClose {
                    break;
                }
                if t == Tok::DictClose {
                    continue;
                }
                if let Some(o) = read(t, lx, depth + 1) {
                    v.push(o);
                }
            }
            Obj::Arr(v)
        }
        Tok::DictOpen => {
            let mut d = Vec::new();
            let mut key: Option<Vec<u8>> = None;
            while let Some(t) = lx.next() {
                if t == Tok::DictClose {
                    break;
                }
                if t == Tok::ArrClose {
                    continue;
                }
                match key.take() {
                    None => {
                        if let Tok::Name(n) = t {
                            key = Some(n.into_owned());
                        } else {
                            // a value without a key: read and drop it
                            let _ = read(t, lx, depth + 1);
                        }
                    }
                    Some(k) => {
                        if let Some(o) = read(t, lx, depth + 1) {
                            d.push((k, o));
                        }
                    }
                }
            }
            Obj::Dict(d)
        }
    })
}

/// Skips the rest of an array or dictionary whose opening token was just
/// read, without recursion.
fn skip_nested(lx: &mut Lexer<'_>) {
    let mut d = 1usize;
    for t in lx.by_ref() {
        match t {
            Tok::ArrOpen | Tok::DictOpen => d += 1,
            Tok::ArrClose | Tok::DictClose => {
                d -= 1;
                if d == 0 {
                    return;
                }
            }
            _ => {}
        }
    }
}

/// Every top-level object of `s` (comments and stray keywords skipped).
pub fn read_all(s: &[u8]) -> Vec<Obj> {
    let mut lx = Lexer::new(s);
    let mut out = Vec::new();
    while let Some(t) = lx.next() {
        match t {
            Tok::DictOpen | Tok::ArrOpen => {
                if let Some(o) = read(t, &mut lx, 0) {
                    out.push(o);
                }
            }
            _ => {}
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec;

    #[test]
    fn dict() {
        let o = read_all(b"<< /A 1 /B [2 (x) /N] /C << /D true >> >>");
        assert_eq!(o.len(), 1);
        assert_eq!(o[0].get(b"A"), Some(&Obj::Num(1.0)));
        assert_eq!(
            o[0].get(b"B"),
            Some(&Obj::Arr(vec![
                Obj::Num(2.0),
                Obj::Str(b"x".to_vec()),
                Obj::Name(b"N".to_vec())
            ]))
        );
        assert_eq!(
            o[0].get(b"C").and_then(|c| c.get(b"D")),
            Some(&Obj::Bool(true))
        );
    }

    #[test]
    fn deep_is_bounded() {
        let s = vec![b'['; 100_000];
        let o = read_all(&s);
        assert!(o.len() <= 1);
    }
}
