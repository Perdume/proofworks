//! What the two formats share: a paragraph's text joined from its text
//! cells, `{{key}}` matching on the joined text, and the holes it yields.

use alloc::string::{String, ToString};
use alloc::vec;
use alloc::vec::Vec;

use crate::plan::{Edit, Rep, Show};
use crate::{Case, PlaceholderKind};

/// Stands for an object, a field boundary or anything else that is not text;
/// a placeholder never crosses it.
pub const BAR: char = '\u{1}';
/// Marks where a field or content control sits in its paragraph (its hole id
/// is in [`PChar::s`]).
pub const MARK: char = '\u{2}';
/// `cell` of a character that belongs to no text cell.
pub const NO_CELL: u32 = u32::MAX;
/// Longest placeholder body between the braces, in characters.
pub const MAX_KEY: usize = 200;

/// One character of a paragraph's joined text and where it came from.
#[derive(Clone, Copy, Debug)]
pub struct PChar {
    pub ch: char,
    pub cell: u32,
    pub s: u32,
    pub e: u32,
}

/// A text cell (`w:t` or `hp:t`): where `xml:space="preserve"` would go.
#[derive(Clone, Copy, Debug)]
pub struct Cell {
    pub insert_at: u32,
    pub preserve: bool,
}

/// A paragraph being read.
#[derive(Clone, Debug, Default)]
pub struct Para {
    pub chars: Vec<PChar>,
    pub cells: Vec<Cell>,
    /// Holes found inside the paragraph by other means (fields, controls).
    pub marks: u32,
}

impl Para {
    /// Adds the decoded characters of raw text `src[a..b]` as cell `cell`.
    pub fn push_text(&mut self, src: &[u8], a: u32, b: u32, cell: u32, cdata: bool) {
        let raw = &src[a as usize..b as usize];
        if cdata {
            if let Ok(s) = core::str::from_utf8(raw) {
                for (i, c) in s.char_indices() {
                    let p = a + i as u32;
                    self.chars.push(PChar { ch: c, cell, s: p, e: p + c.len_utf8() as u32 });
                }
            }
            return;
        }
        crate::xml::decode_each(raw, |c, s, e| {
            let c = if c == '\r' { '\n' } else { c };
            self.chars.push(PChar { ch: c, cell, s: a + s as u32, e: a + e as u32 });
        });
    }

    /// Adds a barrier (`\t`, `\n` or [`BAR`]).
    pub fn push_bar(&mut self, c: char) {
        self.chars.push(PChar { ch: c, cell: NO_CELL, s: 0, e: 0 });
    }

    /// Adds a marker for a hole decided later; returns its index.
    pub fn push_mark(&mut self) -> usize {
        self.chars.push(PChar { ch: MARK, cell: NO_CELL, s: u32::MAX, e: 0 });
        self.marks += 1;
        self.chars.len() - 1
    }
}

/// A placeholder found in the template.
#[derive(Clone, Debug)]
pub struct HoleDef {
    /// Record keys tried in order (a content control's tag, then its title).
    pub keys: Vec<String>,
    /// Text after the first `:` (`{{금액:쉼표}}` → `쉼표`), or a field's picture switch.
    pub spec: String,
    /// MERGEFIELD `\b`: text before a non-empty value.
    pub before: String,
    /// MERGEFIELD `\f`: text after a non-empty value.
    pub after: String,
    /// MERGEFIELD `\*` case switch.
    pub case: Case,
    pub kind: PlaceholderKind,
    pub part: u32,
    /// Index into the template's paragraph texts (for context and preview).
    pub para: u32,
}

/// A paragraph's text with holes, for previews and placeholder context.
#[derive(Clone, Debug)]
pub enum TSeg {
    Text(String),
    Hole(u32),
}

/// Paragraph texts kept for paragraphs that hold a hole.
#[derive(Clone, Debug)]
pub struct ParaText {
    pub segs: Vec<TSeg>,
}

/// Everything found in the parts of one template.
#[derive(Clone, Debug, Default)]
pub struct Found {
    pub holes: Vec<HoleDef>,
    pub texts: Vec<ParaText>,
}

impl Found {
    /// Registers a hole; `para` is fixed later by [`Found::close_para`].
    pub fn hole(&mut self, keys: Vec<String>, spec: String, kind: PlaceholderKind, part: u32) -> u32 {
        self.holes.push(HoleDef {
            keys,
            spec,
            before: String::new(),
            after: String::new(),
            case: Case::None,
            kind,
            part,
            para: u32::MAX,
        });
        (self.holes.len() - 1) as u32
    }

    /// A paragraph text made of one hole (a block-level content control).
    pub fn lone(&mut self, id: u32) {
        self.texts.push(ParaText { segs: vec![TSeg::Hole(id)] });
        self.holes[id as usize].para = (self.texts.len() - 1) as u32;
    }

    /// Finds `{{key}}` in a finished paragraph, records holes and edits, and
    /// keeps the paragraph text when it holds any hole. Returns whether it did.
    /// `preserve` is the attribute to add to a cut text cell's start tag
    /// (Word), or empty (Hangul keeps spaces).
    pub fn close_para(&mut self, para: &Para, part: u32, edits: &mut Vec<Edit>, preserve: &[u8]) -> bool {
        let found = braces(&para.chars);
        if found.is_empty() && para.marks == 0 {
            return false;
        }
        let mut ids: Vec<(usize, usize, u32)> = Vec::with_capacity(found.len());
        let mut touched: Vec<u32> = Vec::new();
        for m in &found {
            let id = self.hole(vec![m.key.clone()], m.spec.clone(), PlaceholderKind::Braces, part);
            ids.push((m.a, m.b, id));
            let mut k = m.a;
            let mut first = true;
            while k < m.b {
                let cell = para.chars[k].cell;
                let s = para.chars[k].s;
                let mut e = para.chars[k].e;
                let mut j = k + 1;
                while j < m.b && para.chars[j].cell == cell {
                    e = e.max(para.chars[j].e);
                    j += 1;
                }
                edits.push(Edit {
                    start: s,
                    end: e,
                    rep: Rep::Hole(id, if first { Show::Value } else { Show::Empty }),
                });
                if !touched.contains(&cell) {
                    touched.push(cell);
                }
                first = false;
                k = j;
            }
        }
        if !preserve.is_empty() {
            let mut done: Vec<u32> = Vec::new();
            for c in touched {
                if let Some(cell) = para.cells.get(c as usize) {
                    // several cells of one `w:t` share its start tag
                    if !cell.preserve && !done.contains(&cell.insert_at) {
                        done.push(cell.insert_at);
                        edits.push(Edit {
                            start: cell.insert_at,
                            end: cell.insert_at,
                            rep: Rep::Gen(preserve.to_vec().into_boxed_slice()),
                        });
                    }
                }
            }
        }
        // paragraph text with holes
        let ti = self.texts.len() as u32;
        let mut segs: Vec<TSeg> = Vec::new();
        let mut buf = String::new();
        let mut k = 0usize;
        let mut mi = 0usize;
        let mut any = false;
        while k < para.chars.len() {
            if mi < ids.len() && ids[mi].0 == k {
                if !buf.is_empty() {
                    segs.push(TSeg::Text(core::mem::take(&mut buf)));
                }
                segs.push(TSeg::Hole(ids[mi].2));
                self.holes[ids[mi].2 as usize].para = ti;
                any = true;
                k = ids[mi].1;
                mi += 1;
                continue;
            }
            let c = para.chars[k];
            match c.ch {
                MARK => {
                    if c.s != u32::MAX {
                        if !buf.is_empty() {
                            segs.push(TSeg::Text(core::mem::take(&mut buf)));
                        }
                        segs.push(TSeg::Hole(c.s));
                        if let Some(h) = self.holes.get_mut(c.s as usize) {
                            h.para = ti;
                        }
                        any = true;
                    }
                }
                BAR => {}
                ch => buf.push(ch),
            }
            k += 1;
        }
        if !buf.is_empty() {
            segs.push(TSeg::Text(buf));
        }
        if any {
            self.texts.push(ParaText { segs });
        }
        any
    }
}

/// A `{{...}}` match over character indices `a..b`.
#[derive(Clone, Debug)]
pub struct Brace {
    pub a: usize,
    pub b: usize,
    pub key: String,
    pub spec: String,
}

fn stops(c: char) -> bool {
    matches!(c, BAR | MARK | '\n' | '\t' | '{')
}

/// Splits a placeholder body into key and spec (`이름`, `금액:쉼표`).
pub fn split_key(body: &str) -> Option<(String, String)> {
    let (k, s) = match body.find([':', '：']) {
        Some(p) => {
            let sep = body[p..].chars().next().map_or(1, char::len_utf8);
            (&body[..p], &body[p + sep..])
        }
        None => (body, ""),
    };
    let k = k.trim();
    if k.is_empty() || k.contains('}') {
        return None;
    }
    Some((k.to_string(), s.trim().to_string()))
}

/// Finds every `{{key}}` / `{{key:spec}}` in joined paragraph characters.
pub fn braces(chars: &[PChar]) -> Vec<Brace> {
    let mut out = Vec::new();
    let n = chars.len();
    let mut i = 0usize;
    while i + 3 < n {
        if chars[i].ch != '{' || chars[i + 1].ch != '{' {
            i += 1;
            continue;
        }
        let mut j = i + 2;
        let mut hit = None;
        while j < n && j - i - 2 <= MAX_KEY {
            let c = chars[j].ch;
            if c == '}' {
                if j + 1 < n && chars[j + 1].ch == '}' {
                    hit = Some(j);
                }
                break;
            }
            if stops(c) {
                break;
            }
            j += 1;
        }
        if let Some(j) = hit {
            let body: String = chars[i + 2..j].iter().map(|c| c.ch).collect();
            if let Some((key, spec)) = split_key(&body) {
                out.push(Brace { a: i, b: j + 2, key, spec });
                i = j + 2;
                continue;
            }
        }
        i += 1;
    }
    out
}

/// Finds the first `{{key}}` in plain text (picture descriptions).
/// The first `{{key}}` of a plain string, and the string with it written as
/// `key` (a picture's alt text in the filled file).
pub fn brace_marker(s: &str) -> Option<(String, String)> {
    let chars: Vec<PChar> = s.chars().map(|ch| PChar { ch, cell: 0, s: 0, e: 0 }).collect();
    let b = braces(&chars).into_iter().next()?;
    let mut out: String = chars[..b.a].iter().map(|c| c.ch).collect();
    out.push_str(&b.key);
    out.extend(chars[b.b..].iter().map(|c| c.ch));
    Some((b.key, String::from(out.trim())))
}
