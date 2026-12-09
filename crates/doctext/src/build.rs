//! Pieces every format uses: the paragraph buffer with marks, the block sink,
//! list counters and label templates.

use alloc::string::String;
use alloc::vec::Vec;

use crate::{Block, Hidden, Mark, MarkKind, Options, Para, Revisions};

/// Most cells a table may have after spans and repeats are spelled out
/// (a tiny file must not ask for billions of empty cells).
pub(crate) const MAX_CELLS: usize = 1 << 20;

/// Text flags while walking runs.
pub(crate) const INS: u8 = 1;
pub(crate) const DEL: u8 = 2;
pub(crate) const HID: u8 = 4;
pub(crate) const NOTEREF: u8 = 8;

/// Whether text with these flags is part of the chosen reading.
pub(crate) fn visible(flags: u8, opts: &Options) -> bool {
    if flags & DEL != 0 && opts.revisions == Revisions::Accept {
        return false;
    }
    if flags & INS != 0 && opts.revisions == Revisions::Reject {
        return false;
    }
    if flags & HID != 0 && opts.hidden == Hidden::Drop {
        return false;
    }
    true
}

/// A paragraph being built.
#[derive(Default)]
pub(crate) struct ParaBuf {
    pub text: String,
    pub marks: Vec<Mark>,
}

impl ParaBuf {
    /// Appends text with flags; returns whether it was kept.
    pub fn push(&mut self, s: &str, flags: u8, opts: &Options) -> bool {
        if !visible(flags, opts) {
            return false;
        }
        if s.is_empty() {
            return true;
        }
        let start = self.text.len();
        self.text.push_str(s);
        let end = self.text.len();
        let show = opts.revisions == Revisions::Show;
        if show && flags & INS != 0 {
            self.mark(start, end, MarkKind::Inserted);
        }
        if show && flags & DEL != 0 {
            self.mark(start, end, MarkKind::Deleted);
        }
        if flags & HID != 0 {
            self.mark(start, end, MarkKind::Hidden);
        }
        if flags & NOTEREF != 0 {
            self.mark(start, end, MarkKind::NoteRef);
        }
        true
    }

    fn mark(&mut self, start: usize, end: usize, kind: MarkKind) {
        if kind != MarkKind::NoteRef {
            for m in self.marks.iter_mut().rev().take(4) {
                if m.kind == kind && m.end == start {
                    m.end = end;
                    return;
                }
            }
        }
        self.marks.push(Mark { start, end, kind });
    }

    /// Appends another buffer (a paragraph merged into this one).
    pub fn append(&mut self, other: ParaBuf) {
        let off = self.text.len();
        self.text.push_str(&other.text);
        for m in other.marks {
            self.mark(m.start + off, m.end + off, m.kind);
        }
    }

    /// Drops leading white space (spaces and tabs), shifting marks.
    pub fn trim_start(&mut self) {
        let n = self.text.len() - self.text.trim_start_matches([' ', '\t']).len();
        if n == 0 {
            return;
        }
        self.text.drain(..n);
        self.marks.retain_mut(|m| {
            m.start = m.start.saturating_sub(n);
            m.end = m.end.saturating_sub(n);
            m.end > m.start
        });
    }

    pub fn into_para(mut self, style_level: u8, list_level: u8, list_label: String) -> Para {
        self.marks.sort_by_key(|m| (m.start, m.kind));
        Para { style_level, list_level, list_label, text: self.text, marks: self.marks }
    }
}

/// A paragraph whose paragraph mark this reading removes, waiting to join the
/// next one. As in Writer, the joined paragraph keeps the first one's look
/// (heading level, list level, label) when the removed range starts after some
/// of its text, and the next one's look when the first keeps no text.
pub(crate) struct Carry {
    pub buf: ParaBuf,
    pub look: Option<(u8, u8, String)>,
}

/// Where blocks go: `pending` (notes, text boxes) follows the next block pushed.
#[derive(Default)]
pub(crate) struct Sink {
    pub blocks: Vec<Block>,
    pub pending: Vec<Block>,
}

impl Sink {
    pub fn push(&mut self, b: Block) {
        self.blocks.push(b);
        self.blocks.append(&mut self.pending);
    }

    /// Everything, pending blocks last.
    pub fn finish(mut self) -> Vec<Block> {
        self.blocks.append(&mut self.pending);
        self.blocks
    }
}

/// The text of a table cell from its blocks (see [`crate::Table`]).
pub(crate) fn cell_text(blocks: &[Block]) -> String {
    let mut lines: Vec<String> = Vec::new();
    for b in blocks {
        match b {
            Block::Para(p) => {
                let mut s = String::new();
                if !p.list_label.is_empty() {
                    s.push_str(&p.list_label);
                    s.push(' ');
                }
                s.push_str(&p.text);
                lines.push(s);
            }
            Block::Table(t) => {
                for row in &t.rows {
                    let cells: Vec<String> = row.iter().map(|c| c.replace('\n', " ")).collect();
                    lines.push(cells.join("\t"));
                }
            }
            Block::Note(_) => {}
        }
    }
    lines.join("\n")
}

/// Counters of a multi-level list.
#[derive(Clone, Debug, Default)]
pub(crate) struct Counters {
    vals: [Option<i64>; 10],
}

impl Counters {
    /// Counts an item at `level` (0-based): starts at `start` or adds one, and
    /// restarts every deeper level. A shallower level never used takes its start
    /// value and counts as used (a `1.1.` heading first makes the next top one `2.`).
    pub fn bump(&mut self, level: usize, start: i64, start_of: impl Fn(usize) -> i64) {
        let level = level.min(9);
        for l in 0..level {
            if self.vals[l].is_none() {
                self.vals[l] = Some(start_of(l));
            }
        }
        self.vals[level] = Some(match self.vals[level] {
            Some(v) => v.saturating_add(1),
            None => start,
        });
        for v in &mut self.vals[level + 1..] {
            *v = None;
        }
    }

    /// The value shown for `level`: its counter, or `start` if never used.
    pub fn get(&self, level: usize, start: i64) -> i64 {
        self.vals.get(level).copied().flatten().unwrap_or(start)
    }

    /// Sets a level's counter to `v`: the next item shows `v + 1`.
    pub fn restart_to(&mut self, level: usize, v: i64) {
        if let Some(x) = self.vals.get_mut(level) {
            *x = Some(v);
        }
    }

    /// Forgets a level's counter: the next item shows the level's start value.
    pub fn restart(&mut self, level: usize) {
        if let Some(v) = self.vals.get_mut(level) {
            *v = None;
        }
    }
}

/// Expands a label template. `%N` (Word, `close` none), `^N` (Hangul) or `%N%`
/// (LibreOffice, `close` `%`) refer to the number of level N (1-based).
pub(crate) fn expand(
    template: &str,
    marker: char,
    close: Option<char>,
    mut level: impl FnMut(usize) -> String,
) -> String {
    let mut out = String::new();
    let mut it = template.chars().peekable();
    while let Some(c) = it.next() {
        if c == marker {
            if let Some(d) = it.peek().and_then(|d| d.to_digit(10)) {
                it.next();
                let mut n = d as usize;
                // Hangul has levels up to 10: "^10"
                if n == 1 && marker == '^' && it.peek() == Some(&'0') {
                    it.next();
                    n = 10;
                }
                if let Some(cl) = close {
                    if it.peek() == Some(&cl) {
                        it.next();
                    }
                }
                if n >= 1 {
                    out.push_str(&level(n));
                }
                continue;
            }
        }
        out.push(c);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn templates_and_counters() {
        let mut c = Counters::default();
        c.bump(0, 1, |_| 1);
        c.bump(1, 1, |_| 1);
        c.bump(1, 1, |_| 1);
        assert_eq!(expand("%1.%2.", '%', None, |n| alloc::format!("{}", c.get(n - 1, 1))), "1.2.");
        c.bump(0, 1, |_| 1);
        assert_eq!(c.get(1, 1), 1);
        assert_eq!(expand("^1)", '^', None, |_| "가".into()), "가)");
        assert_eq!(expand("%1%.%2%.", '%', Some('%'), |n| alloc::format!("{n}")), "1.2.");
        let opts = Options { revisions: Revisions::Show, ..Options::default() };
        let mut p = ParaBuf::default();
        p.push("a", INS, &opts);
        p.push("b", INS | HID, &opts);
        assert_eq!(p.marks.len(), 2);
        assert_eq!((p.marks[0].start, p.marks[0].end), (0, 2));
    }
}
