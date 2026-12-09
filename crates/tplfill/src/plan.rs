//! A part compiled into pieces: bytes copied from the template, generated
//! bytes, and holes that take a value from the record.
//!
//! Scanning a part once at [`crate::Template::open`] yields a list of edits
//! (byte ranges of the source and what replaces them). Compiling sorts them,
//! drops every edit inside a larger one (a content control replaced whole
//! takes the placeholders inside it with it), and leaves a flat piece list,
//! so filling a record is copying slices and writing values.

use alloc::boxed::Box;
use alloc::vec::Vec;

/// Writes picture piece `(slot, sub)` in place of template bytes `orig`;
/// false keeps them.
pub type PicWriter<'a> = dyn FnMut(u32, u8, (u32, u32), &mut Vec<u8>) -> bool + 'a;

/// What a hole writes when the record has its key.
#[derive(Clone, Debug)]
pub enum Show {
    /// The value, escaped for element text.
    Value,
    /// Nothing (the tail of a placeholder cut across runs).
    Empty,
    /// `prefix`, the value, `suffix` (a whole run made for a field).
    Wrap(Box<[u8]>, Box<[u8]>),
}

/// What replaces a byte range of the template.
#[derive(Clone, Debug)]
pub enum Rep {
    /// Always these bytes.
    Gen(Box<[u8]>),
    /// Hole `id`: `show` when the record has the key, the template bytes otherwise.
    Hole(u32, Show),
    /// Picture slot `id`, piece `sub`: new bytes when the person has a picture,
    /// the template bytes otherwise.
    Pic(u32, u8),
}

/// One edit: replace `start..end` of the source.
#[derive(Clone, Debug)]
pub struct Edit {
    pub start: u32,
    pub end: u32,
    pub rep: Rep,
}

#[derive(Clone, Debug)]
enum Piece {
    Lit(u32, u32),
    Gen(Box<[u8]>),
    Hole { id: u32, show: Show, orig: (u32, u32) },
    Pic { id: u32, sub: u8, orig: (u32, u32) },
}

/// A compiled part.
#[derive(Clone, Debug, Default)]
pub struct Plan {
    pieces: Vec<Piece>,
    len_hint: usize,
}

/// Sorts edits and keeps the outermost of any nested ones. An insertion
/// (empty range) at the start of a replaced range is kept and goes first; one
/// strictly inside a replaced range is dropped with everything else there.
pub fn settle(mut edits: Vec<Edit>) -> Vec<Edit> {
    edits.sort_by(|a, b| a.start.cmp(&b.start).then((a.end > a.start).cmp(&(b.end > b.start))).then(b.end.cmp(&a.end)));
    let mut out: Vec<Edit> = Vec::with_capacity(edits.len());
    let mut last_end = 0u32;
    for e in edits {
        if e.start < last_end {
            continue;
        }
        last_end = last_end.max(e.end);
        out.push(e);
    }
    out
}

impl Plan {
    /// Compiles settled edits over a source of `len` bytes.
    pub fn compile(len: u32, edits: &[Edit]) -> Plan {
        let mut pieces = Vec::with_capacity(edits.len() * 2 + 1);
        let mut at = 0u32;
        for e in edits {
            if e.start > at {
                pieces.push(Piece::Lit(at, e.start));
            }
            match &e.rep {
                Rep::Gen(b) => {
                    if !b.is_empty() {
                        pieces.push(Piece::Gen(b.clone()));
                    }
                }
                Rep::Hole(id, show) => pieces.push(Piece::Hole { id: *id, show: show.clone(), orig: (e.start, e.end) }),
                Rep::Pic(id, sub) => pieces.push(Piece::Pic { id: *id, sub: *sub, orig: (e.start, e.end) }),
            }
            at = at.max(e.end);
        }
        if len > at {
            pieces.push(Piece::Lit(at, len));
        }
        Plan { pieces, len_hint: len as usize }
    }

    /// Hole ids the plan uses.
    pub fn holes(&self) -> impl Iterator<Item = u32> + '_ {
        self.pieces.iter().filter_map(|p| match p {
            Piece::Hole { id, .. } => Some(*id),
            _ => None,
        })
    }

    /// Picture slot ids the plan uses.
    pub fn pics(&self) -> impl Iterator<Item = u32> + '_ {
        self.pieces.iter().filter_map(|p| match p {
            Piece::Pic { id, .. } => Some(*id),
            _ => None,
        })
    }

    /// Writes the filled part. `vals[id]` is the escaped value of hole `id`
    /// (`None`: the record lacks the key, keep the template bytes); `pic(id,
    /// sub, orig, out)` writes a picture piece in place of template bytes
    /// `orig` and returns false to keep them.
    pub fn render(&self, src: &[u8], vals: &[Option<Vec<u8>>], pic: &mut PicWriter<'_>, out: &mut Vec<u8>) {
        out.reserve(self.len_hint + 256);
        for p in &self.pieces {
            match p {
                Piece::Lit(a, b) => out.extend_from_slice(&src[*a as usize..*b as usize]),
                Piece::Gen(b) => out.extend_from_slice(b),
                Piece::Hole { id, show, orig } => match vals.get(*id as usize).and_then(|v| v.as_ref()) {
                    None => out.extend_from_slice(&src[orig.0 as usize..orig.1 as usize]),
                    Some(v) => match show {
                        Show::Value => out.extend_from_slice(v),
                        Show::Empty => {}
                        Show::Wrap(a, b) => {
                            out.extend_from_slice(a);
                            out.extend_from_slice(v);
                            out.extend_from_slice(b);
                        }
                    },
                },
                Piece::Pic { id, sub, orig } => {
                    if !pic(*id, *sub, *orig, out) {
                        out.extend_from_slice(&src[orig.0 as usize..orig.1 as usize]);
                    }
                }
            }
        }
    }
}
