//! doccompare: what changed between two versions of a contract, a regulation or a press
//! release, read from Word (.docx), Hangul (.hwpx), ODT or text files, or pasted text.
//!
//! A product bundle of the workspace's engines: `wdiff` (word-level Korean comparison with
//! amount, date, period, ratio and clause classes), `zipkit` (the document package), `hanenc`
//! (text file encodings), `hwp5read` (Hangul's binary .hwp) and `doctext` (the body of .docx,
//! .hwpx and .odt files with headings, list numbers, tables, notes and tracked changes). The
//! same code runs the command line tool and, compiled to WebAssembly, the offline page
//! `apps/doccompare`.
//!
//! ```
//! use doccompare::{compare, Input, Options};
//! let old = Input::paste("제3조(기간) 계약 기간은 30일로 한다.\n제4조(대금) 금 9,400,000원");
//! let new = Input::paste("제3조(기간) 계약 기간은 60일로 한다.\n제4조(대금) 금 9,900,000원");
//! let c = compare(&old, &new, &Options::default()).unwrap();
//! assert_eq!(c.changes.len(), 2);
//! assert_eq!(c.changes[0].label_ko(), "기간");
//! assert_eq!(c.changes[0].where_ko, "제3조(기간)");
//! ```
#![deny(unsafe_code)]

pub mod csv;
pub mod input;
pub mod json;
pub mod lin;
mod page;
pub mod pdf;
pub mod report;
pub mod view;
#[cfg(target_arch = "wasm32")]
mod wasm;

/// How to read tracked changes (변경 추적) left in a file.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Tracked {
    /// Every change accepted: the version the author proposes.
    #[default]
    Accept,
    /// Every change rejected: the version before the tracked edits.
    Reject,
}

pub use input::{Format, LoadError, Loaded};
use lin::Linear;
pub use wdiff::{Class, Kind};

/// What to compare.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Options {
    /// Leave out spacing-only changes. Default true.
    pub ignore_space: bool,
    /// Leave out changes in how a number is written (`1,000,000` → `1000000`). Default false.
    pub ignore_number_format: bool,
    /// A single line break is a space; paragraphs end at blank lines (text from a PDF).
    /// Default false.
    pub ignore_line_breaks: bool,
    /// Report moved paragraphs as moves. Default true.
    pub moves: bool,
    /// Read tracked changes as accepted (default) or rejected.
    pub tracked: Tracked,
}

impl Default for Options {
    fn default() -> Options {
        Options {
            ignore_space: true,
            ignore_number_format: false,
            ignore_line_breaks: false,
            moves: true,
            tracked: Tracked::Accept,
        }
    }
}

impl Options {
    fn wdiff(&self) -> wdiff::Options {
        wdiff::Options {
            ignore_space: self.ignore_space,
            ignore_number_format: self.ignore_number_format,
            ignore_line_breaks: self.ignore_line_breaks,
            moves: self.moves,
            chars: true,
        }
    }

    /// The options in words, for the report.
    pub fn describe_ko(&self, any_tracked: bool) -> Vec<&'static str> {
        let mut v = Vec::new();
        v.push(if self.ignore_space { "띄어쓰기 차이 무시" } else { "띄어쓰기 차이도 표시" });
        if self.ignore_number_format {
            v.push("숫자 표기 차이 무시(1,000,000 = 1000000)");
        }
        if self.ignore_line_breaks {
            v.push("줄바꿈 차이 무시(빈 줄에서만 문단이 나뉨)");
        }
        if !self.moves {
            v.push("옮긴 문단을 삭제와 추가로 표시");
        }
        if any_tracked {
            v.push(match self.tracked {
                Tracked::Accept => "변경 추적: 모두 수락한 판으로 읽음",
                Tracked::Reject => "변경 추적: 모두 거부한 판으로 읽음",
            });
        }
        v
    }
}

/// One file or pasted text.
#[derive(Clone, Debug)]
pub struct Input<'a> {
    /// File name as dropped; empty for pasted text.
    pub name: String,
    pub bytes: &'a [u8],
    pub pasted: bool,
}

impl<'a> Input<'a> {
    pub fn file(name: &str, bytes: &'a [u8]) -> Input<'a> {
        Input { name: name.to_string(), bytes, pasted: false }
    }

    pub fn paste(text: &'a str) -> Input<'a> {
        Input { name: String::new(), bytes: text.as_bytes(), pasted: true }
    }
}

/// One side of the comparison.
#[derive(Clone, Debug)]
pub struct Side {
    pub name: String,
    pub format: Format,
    pub lin: Linear,
    pub tracked: usize,
    pub hidden: usize,
    pub encoding: Option<&'static str>,
    /// What the reader left out, in Korean.
    pub warnings: Vec<String>,
    /// What was read (the blocks `lin` was made from).
    pub doc: doctext::Doc,
}

impl Side {
    /// What to call this side in a sentence: its file name, or "붙여넣은 글".
    pub fn title(&self) -> &str {
        if self.name.is_empty() { self.format.label_ko() } else { &self.name }
    }
}

/// A change as a person reads it: one per hunk, a moved paragraph once.
#[derive(Clone, Debug)]
pub struct Change {
    /// 1-based number in the list.
    pub n: usize,
    /// Index of the hunk in `diff.hunks` (for a move, the arrival half).
    pub hunk: usize,
    /// For a move, the departure half.
    pub from: Option<usize>,
    pub kind: Kind,
    pub class: Class,
    pub old: String,
    pub new: String,
    /// Where in the new version (in the old version for a deletion).
    pub where_ko: String,
    /// For a move: where it was in the old version.
    pub from_ko: Option<String>,
    /// A few words of the new version around the change (the old one for a deletion).
    pub before: String,
    pub after: String,
    /// The change lies in a table cell.
    pub in_table: bool,
    /// Character detail: byte ranges inside `old` and `new` that differ.
    pub old_parts: Vec<(usize, usize)>,
    pub new_parts: Vec<(usize, usize)>,
}

impl Change {
    pub fn label_ko(&self) -> &'static str {
        self.class.label_ko()
    }

    pub fn kind_ko(&self) -> &'static str {
        self.kind.label_ko()
    }

    pub fn is_key(&self) -> bool {
        self.class.is_key_term()
    }
}

#[derive(Clone, Debug)]
pub struct Comparison {
    pub a: Side,
    pub b: Side,
    pub diff: wdiff::Diff,
    pub changes: Vec<Change>,
    /// Change number of each hunk (both halves of a move carry the same number).
    pub hunk_change: Vec<usize>,
    pub opts: Options,
}

/// Which input could not be read, and why.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CompareError {
    /// `'a'` (old version) or `'b'` (new version).
    pub side: char,
    pub error: LoadError,
}

impl CompareError {
    pub fn message_ko(&self) -> String {
        format!("{}: {}", if self.side == 'a' { "옛 판" } else { "새 판" }, self.error.message_ko())
    }
}

impl std::fmt::Display for CompareError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message_ko())
    }
}

/// Reads one input into a [`Side`].
pub fn read_side(inp: &Input, opts: &Options) -> Result<Side, LoadError> {
    let l = input::load(inp.bytes, inp.pasted, opts.tracked, opts.ignore_line_breaks)?;
    let lin = lin::linearize(&l.doc, opts.ignore_line_breaks);
    Ok(Side {
        name: inp.name.clone(),
        format: l.format,
        lin,
        tracked: l.tracked,
        hidden: l.hidden,
        encoding: l.encoding,
        warnings: l.warnings,
        doc: l.doc,
    })
}

/// A PDF is read without its running headers and footers (they repeat on every page), so a
/// document compared with a PDF is compared without its own; and a PDF of one page, where
/// nothing repeats, loses a first or last paragraph that is the other version's header or
/// footer.
fn without_running(doc: &mut Side, pdf: &mut Side, opts: &Options) {
    use doctext::NoteKind;
    let running: Vec<String> = doc
        .doc
        .blocks
        .iter()
        .filter_map(|b| match b {
            doctext::Block::Note(n) if matches!(n.kind, NoteKind::Header | NoteKind::Footer) => Some(
                n.blocks
                    .iter()
                    .filter_map(|b| if let doctext::Block::Para(p) = b { Some(p.text.as_str()) } else { None })
                    .collect::<Vec<_>>()
                    .join(" "),
            ),
            _ => None,
        })
        .collect();
    if running.is_empty() {
        return;
    }
    doc.doc
        .blocks
        .retain(|b| !matches!(b, doctext::Block::Note(n) if matches!(n.kind, NoteKind::Header | NoteKind::Footer)));
    doc.lin = lin::linearize(&doc.doc, opts.ignore_line_breaks);
    doc.warnings
        .push(String::from("머리말·꼬리말은 빼고 비교했어요(PDF는 쪽마다 되풀이되는 머리말·꼬리말을 빼고 읽어서)."));
    // digits stand for any number (page numbers), white space is left out
    let shape = |s: &str| -> String {
        s.chars().filter(|c| !c.is_whitespace()).map(|c| if c.is_ascii_digit() { '#' } else { c }).collect()
    };
    let running: Vec<String> = running.iter().map(|t| shape(t)).filter(|t| !t.is_empty()).collect();
    let is_running = |b: &doctext::Block| matches!(b, doctext::Block::Para(p) if running.contains(&shape(&p.text)));
    let before = pdf.doc.blocks.len();
    for _ in 0..2 {
        if pdf.doc.blocks.first().is_some_and(is_running) {
            pdf.doc.blocks.remove(0);
        }
        if pdf.doc.blocks.last().is_some_and(is_running) {
            pdf.doc.blocks.pop();
        }
    }
    if pdf.doc.blocks.len() != before {
        pdf.lin = lin::linearize(&pdf.doc, opts.ignore_line_breaks);
    }
}

fn snippet_before(text: &str, start: usize, floor: usize) -> String {
    let s = &text[floor.min(start)..start];
    let chars: Vec<char> = s.chars().collect();
    let k = chars.len().saturating_sub(16);
    let mut out: String = chars[k..].iter().collect();
    if k > 0 {
        out.insert(0, '…');
    }
    out.replace('\n', " ")
}

fn snippet_after(text: &str, end: usize, ceil: usize) -> String {
    let s = &text[end..ceil.max(end)];
    let mut out: String = s.chars().take(16).collect();
    if s.chars().count() > 16 {
        out.push('…');
    }
    out.replace('\n', " ")
}

/// Compares two inputs.
pub fn compare(a: &Input, b: &Input, opts: &Options) -> Result<Comparison, CompareError> {
    let sa = read_side(a, opts).map_err(|error| CompareError { side: 'a', error })?;
    let sb = read_side(b, opts).map_err(|error| CompareError { side: 'b', error })?;
    Ok(compare_sides(sa, sb, opts))
}

fn line_start(t: &str, p: usize) -> bool {
    p == 0 || t.as_bytes()[p - 1] == b'\n'
}

/// Slides a pure insertion or deletion (also each half of a move) along the text it repeats
/// until it starts at the beginning of a paragraph, when it can: wdiff may report a deleted
/// paragraph as `.⏎Next paragraph` (sharing the full stop before it) where a reader expects
/// `Next paragraph.⏎`. The diff stays exact: only equal text moves across the hunk.
fn slide(d: &mut wdiff::Diff, a: &str, b: &str) {
    const MAX: usize = 256;
    for i in 0..d.hunks.len() {
        let h = &d.hunks[i];
        let (del, ins) = (h.b_range.is_empty() && !h.a_range.is_empty(), h.a_range.is_empty() && !h.b_range.is_empty());
        if !(del || ins) {
            continue;
        }
        // the side with the text (t, r) and the other side (o, p)
        let (t, o, r, p) =
            if del { (a, b, h.a_range.clone(), h.b_range.start) } else { (b, a, h.b_range.clone(), h.a_range.start) };
        if line_start(t, r.start) {
            continue;
        }
        let side_range = |k: usize| if del { &d.hunks[k].a_range } else { &d.hunks[k].b_range };
        let other_pos = |k: usize| if del { d.hunks[k].b_range.clone() } else { d.hunks[k].a_range.clone() };
        let (lo_t, lo_o) = if i > 0 { (side_range(i - 1).end, other_pos(i - 1).end) } else { (0, 0) };
        let (hi_t, hi_o) =
            if i + 1 < d.hunks.len() { (side_range(i + 1).start, other_pos(i + 1).start) } else { (t.len(), o.len()) };
        let (tb, ob) = (t.as_bytes(), o.as_bytes());
        let mut best: Option<isize> = None;
        // right: t[r.start + k] == t[r.end + k], and o after p matches
        let mut k = 0usize;
        while k < MAX
            && r.end + k < hi_t
            && p + k < hi_o
            && tb[r.start + k] == tb[r.end + k]
            && ob[p + k] == tb[r.end + k]
        {
            k += 1;
            if t.is_char_boundary(r.start + k) && line_start(t, r.start + k) {
                best = Some(k as isize);
                break;
            }
        }
        // left: t[r.start - k - 1] == t[r.end - k - 1], and o before p matches
        let mut k = 0usize;
        while k < MAX
            && r.start > lo_t + k
            && p > lo_o + k
            && tb[r.start - k - 1] == tb[r.end - k - 1]
            && ob[p - k - 1] == tb[r.start - k - 1]
        {
            k += 1;
            if t.is_char_boundary(r.start - k) && line_start(t, r.start - k) {
                if best.is_none_or(|b| (k as isize) < b) {
                    best = Some(-(k as isize));
                }
                break;
            }
        }
        let Some(k) = best else { continue };
        let mv = |x: usize| (x as isize + k) as usize;
        let h = &mut d.hunks[i];
        if del {
            h.a_range = mv(h.a_range.start)..mv(h.a_range.end);
            h.b_range = mv(h.b_range.start)..mv(h.b_range.start);
        } else {
            h.b_range = mv(h.b_range.start)..mv(h.b_range.end);
            h.a_range = mv(h.a_range.start)..mv(h.a_range.start);
            h.new = b[h.b_range.clone()].to_string();
        }
    }
}

pub fn compare_sides(mut a: Side, mut b: Side, opts: &Options) -> Comparison {
    match (a.format == Format::Pdf, b.format == Format::Pdf) {
        (true, false) => without_running(&mut b, &mut a, opts),
        (false, true) => without_running(&mut a, &mut b, opts),
        _ => {}
    }
    let mut d = wdiff::diff(&a.lin.text, &b.lin.text, &opts.wdiff());
    slide(&mut d, &a.lin.text, &b.lin.text);
    let mut hunk_change = vec![0usize; d.hunks.len()];
    let mut changes = Vec::new();
    for (i, h) in d.hunks.iter().enumerate() {
        // a move is listed once, at its arrival
        if h.kind == Kind::Move && h.b_range.is_empty() {
            continue;
        }
        let n = changes.len() + 1;
        hunk_change[i] = n;
        let from = if h.kind == Kind::Move { h.pair } else { None };
        if let Some(p) = from {
            hunk_change[p] = n;
        }
        // where: in the new version, but a deletion lives in the old one
        let (side, pos, end) = if h.kind == Kind::Delete {
            (&a, h.a_range.start, h.a_range.end)
        } else {
            (&b, h.b_range.start, h.b_range.end)
        };
        let unit = side.lin.unit_at(pos);
        let where_ko = unit.map(|u| side.lin.where_ko(u)).unwrap_or_default();
        let in_table = unit.is_some_and(|u| matches!(side.lin.units[u].loc, lin::Loc::Cell { .. }));
        let (floor, ceil) = match unit {
            Some(u) => {
                let un = &side.lin.units[u];
                let last = side.lin.unit_at(end.max(pos + 1).min(side.lin.text.len()).saturating_sub(1)).unwrap_or(u);
                (un.start.min(pos), side.lin.units[last].end.max(end))
            }
            None => (pos, end),
        };
        let before = snippet_before(&side.lin.text, pos, floor);
        let after = snippet_after(&side.lin.text, end, ceil);
        let (old_range, from_ko) = match from {
            Some(p) => {
                let ph = &d.hunks[p];
                let u = a.lin.unit_at(ph.a_range.start);
                (ph.a_range.clone(), u.map(|u| a.lin.where_ko(u)))
            }
            None => (h.a_range.clone(), None),
        };
        let old = a.lin.text[old_range.clone()].to_string();
        let mut old_parts = Vec::new();
        let mut new_parts = Vec::new();
        for p in &h.parts {
            if p.a_range.start >= old_range.start && p.a_range.end <= old_range.end && !p.a_range.is_empty() {
                old_parts.push((p.a_range.start - old_range.start, p.a_range.end - old_range.start));
            }
            if p.b_range.start >= h.b_range.start && p.b_range.end <= h.b_range.end && !p.b_range.is_empty() {
                new_parts.push((p.b_range.start - h.b_range.start, p.b_range.end - h.b_range.start));
            }
        }
        changes.push(Change {
            n,
            hunk: i,
            from,
            kind: h.kind,
            class: h.class,
            old,
            new: h.new.clone(),
            where_ko,
            from_ko,
            before,
            after,
            in_table,
            old_parts,
            new_parts,
        });
    }
    Comparison { a, b, diff: d, changes, hunk_change, opts: *opts }
}

impl Comparison {
    /// Changes of amounts, dates, periods, ratios and clause numbers.
    pub fn key_changes(&self) -> impl Iterator<Item = &Change> {
        self.changes.iter().filter(|c| c.is_key())
    }

    pub fn stats(&self) -> wdiff::Stats {
        self.diff.stats()
    }

    /// Notes for the person about how the files were read.
    pub fn notes_ko(&self) -> Vec<String> {
        let mut v = Vec::new();
        for (s, which) in [(&self.a, "옛 판"), (&self.b, "새 판")] {
            if s.tracked > 0 {
                v.push(format!(
                    "{which}에 변경 추적 표시가 {}곳 있어요. {} 판으로 읽었어요.",
                    s.tracked,
                    if self.opts.tracked == Tracked::Accept { "모두 수락한" } else { "모두 거부한" }
                ));
            }
            if s.hidden > 0 {
                v.push(format!("{which}에 숨긴 글자가 {}곳 있어요. 숨긴 글자도 비교에 넣었어요.", s.hidden));
            }
            for w in &s.warnings {
                v.push(format!("{which}: {w}"));
            }
            if s.lin.units.is_empty() {
                v.push(format!("{which}에서 읽을 글자를 찾지 못했어요."));
            }
        }
        v
    }

    /// The change list as the command line prints it.
    pub fn text_report(&self, key_only: bool) -> String {
        let mut out = String::new();
        for c in &self.changes {
            if key_only && !c.is_key() {
                continue;
            }
            let one = |s: &str| {
                let s = s.trim_matches('\n').replace('\n', "⏎");
                if s.chars().count() > 80 { format!("{}…", s.chars().take(80).collect::<String>()) } else { s }
            };
            let what = match c.kind {
                Kind::Insert => format!("+ {}", one(&c.new)),
                Kind::Delete => format!("- {}", one(&c.old)),
                Kind::Replace => format!("{} → {}", one(&c.old), one(&c.new)),
                Kind::Move => format!("{} ({}에서 옮김)", one(&c.new), c.from_ko.as_deref().unwrap_or("")),
            };
            out.push_str(&format!("{:>4}. [{}] {} · {}: {}\n", c.n, c.label_ko(), c.kind_ko(), c.where_ko, what));
        }
        let s = self.stats();
        let mut by: Vec<String> = Vec::new();
        for cl in Class::ALL {
            let k = s.count(cl);
            if k > 0 {
                by.push(format!("{} {}", cl.label_ko(), k));
            }
        }
        if s.changes == 0 {
            out.push_str("바뀐 곳 없음\n");
        } else {
            out.push_str(&format!("바뀐 곳 {}곳 ({})\n", s.changes, by.join(", ")));
        }
        out
    }
}
