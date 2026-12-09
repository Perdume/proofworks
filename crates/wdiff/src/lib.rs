//! Document comparison for Korean text without dependencies: `no_std` + `alloc`,
//! `forbid(unsafe_code)`, builds for wasm32.
//!
//! Two versions of a contract, a regulation or a press release go in; the places that changed
//! come out, each as a [`Hunk`] with byte ranges in both texts, a [`Kind`] (insert, delete,
//! replace, move) and a [`Class`] that says what kind of thing changed: an amount, a date, a
//! period, a ratio, a clause number, another number, words, only the way something is written,
//! or only spacing.
//!
//! ```
//! let old = "제7조(대금) 갑은 을에게 금 9,400,000원(부가세 별도)을 지급한다. 지급은 30일 이내로 한다.";
//! let new = "제7조(대금) 갑은 을에게 금 9,900,000원(부가세 별도)을 지급한다. 지급은 60일 이내로 한다.";
//! let d = wdiff::diff(old, new, &wdiff::Options::default());
//! let changes: Vec<(&str, &str, wdiff::Class)> =
//!     d.hunks.iter().map(|h| (&old[h.a_range.clone()], &new[h.b_range.clone()], h.class)).collect();
//! assert_eq!(changes, [
//!     ("9,400,000원", "9,900,000원", wdiff::Class::Amount),
//!     ("30일", "60일", wdiff::Class::Period),
//! ]);
//! assert_eq!(wdiff::apply(old, &d), new);
//! ```
//!
//! How: the texts are cut into tokens that fit Korean ([`tokens`]): an eojeol keeps its
//! particles (`을에게`) but numbers, units, brackets and punctuation come apart
//! (`9,400,000` `원` `(` `부가세`). Paragraphs are aligned first (patience: paragraphs that occur
//! once in each version anchor the rest), equal paragraphs that changed place become moves,
//! and the paragraphs between anchors are compared token by token (Myers, after patience
//! anchors on tokens). A changed number keeps its unit with it (`30일 → 60일`), and the
//! characters that differ inside a replaced piece are listed in [`Hunk::parts`].
//!
//! [`apply`]`(a, &diff(a, b, opts))` gives back `b` exactly when spacing and number-format
//! changes are kept ([`Options::EXACT`]); with the defaults it gives `b` up to the spacing
//! changes that were left out.
#![no_std]
#![forbid(unsafe_code)]

extern crate alloc;
#[cfg(feature = "std")]
extern crate std;

mod align;
mod classify;
mod engine;
pub mod json;
mod token;

use alloc::string::String;
use alloc::vec::Vec;
use core::ops::Range;

pub use token::{TokenKind, tokens};

/// What to compare and what to report.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Options {
    /// Leave out changes of white space only: spaces added or removed (`계좌 이체` →
    /// `계좌이체`), several spaces, tabs, full-width or no-break spaces, a line break instead of
    /// a space. They are counted in [`Diff::ignored_space`]. Default true.
    pub ignore_space: bool,
    /// Leave out changes in how a number or a letter is written when it means the same:
    /// `1,000,000` → `1000000`, `05` → `5`, `3.50` → `3.5`, full-width `２０２６` → `2026`,
    /// Hangul saved as separate jamo (NFD) → syllables. Counted in [`Diff::ignored_format`].
    /// Default false: such a change is reported with [`Class::Format`].
    pub ignore_number_format: bool,
    /// A single line break inside a paragraph counts as a space, and paragraphs end at blank
    /// lines: for text copied out of a PDF or wrapped by hand. Default false: every line is a
    /// paragraph.
    pub ignore_line_breaks: bool,
    /// Report a paragraph that went elsewhere as a move (two hunks of kind [`Kind::Move`])
    /// instead of a deletion and an insertion. Default true.
    pub moves: bool,
    /// Fill [`Hunk::parts`] with the characters that differ inside a replacement. Default true.
    pub chars: bool,
}

impl Default for Options {
    fn default() -> Options {
        Options { ignore_space: true, ignore_number_format: false, ignore_line_breaks: false, moves: true, chars: true }
    }
}

impl Options {
    /// Every difference is reported, spacing included: `apply(a, &diff(a, b, &EXACT)) == b`.
    pub const EXACT: Options = Options {
        ignore_space: false,
        ignore_number_format: false,
        ignore_line_breaks: false,
        moves: true,
        chars: true,
    };
}

/// The shape of a change.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Kind {
    /// Text only in the new version (`a_range` is empty).
    Insert,
    /// Text only in the old version (`b_range` is empty).
    Delete,
    /// Text of the old version replaced by other text.
    Replace,
    /// Half of a moved paragraph: the half whose `b_range` is empty is where it left the old
    /// version, the half whose `a_range` is empty is where it arrived in the new one;
    /// [`Hunk::pair`] links them.
    Move,
}

/// What changed. Classes are ordered by how much a reader of a contract cares: when a change
/// touches several things, it gets the first that applies.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Class {
    /// A sum of money: a number with 원, 만원, 달러, ... or a currency sign; 금 일천만원정.
    Amount,
    /// A calendar date or a time of day: `2026. 12. 9.`, `12월 9일`, `2027년`, `15:00`, `(목)`.
    Date,
    /// A length of time: `30일 이내`, `3개월`, `2년간`, `14영업일`.
    Period,
    /// A rate or share: `10%`, `5퍼센트`, `3분의 1`, `2배`.
    Ratio,
    /// An article, paragraph or item number: `제5조`, `제2항`, `①`.
    Clause,
    /// Another number: a count, a quantity.
    Number,
    /// Words.
    Text,
    /// Only the way something is written: `1,000` → `1000`, full-width digits, Hangul jamo.
    Format,
    /// Only white space.
    Space,
}

impl Class {
    pub const ALL: [Class; 9] = [
        Class::Amount,
        Class::Date,
        Class::Period,
        Class::Ratio,
        Class::Clause,
        Class::Number,
        Class::Text,
        Class::Format,
        Class::Space,
    ];

    /// Lower-case English name, as in the JSON output.
    pub fn name(self) -> &'static str {
        match self {
            Class::Amount => "amount",
            Class::Date => "date",
            Class::Period => "period",
            Class::Ratio => "ratio",
            Class::Clause => "clause",
            Class::Number => "number",
            Class::Text => "text",
            Class::Format => "format",
            Class::Space => "space",
        }
    }

    /// Korean label for a screen: 금액, 날짜, 기간, 비율, 조항, 숫자, 글자, 표기, 띄어쓰기.
    pub fn label_ko(self) -> &'static str {
        match self {
            Class::Amount => "금액",
            Class::Date => "날짜",
            Class::Period => "기간",
            Class::Ratio => "비율",
            Class::Clause => "조항",
            Class::Number => "숫자",
            Class::Text => "글자",
            Class::Format => "표기",
            Class::Space => "띄어쓰기",
        }
    }

    /// Amount, date, period, ratio and clause changes: the ones to check first in a contract.
    pub fn is_key_term(self) -> bool {
        matches!(self, Class::Amount | Class::Date | Class::Period | Class::Ratio | Class::Clause)
    }
}

impl Kind {
    pub fn name(self) -> &'static str {
        match self {
            Kind::Insert => "insert",
            Kind::Delete => "delete",
            Kind::Replace => "replace",
            Kind::Move => "move",
        }
    }

    /// Korean label: 추가, 삭제, 바꿈, 이동.
    pub fn label_ko(self) -> &'static str {
        match self {
            Kind::Insert => "추가",
            Kind::Delete => "삭제",
            Kind::Replace => "바꿈",
            Kind::Move => "이동",
        }
    }
}

/// Characters that differ inside a hunk: a range of the old text and the range of the new text
/// that replaces it (one of them may be empty).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Part {
    pub a_range: Range<usize>,
    pub b_range: Range<usize>,
}

/// One change. Ranges are byte offsets on character boundaries; the hunks of a [`Diff`] are
/// sorted and do not overlap, on either side.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Hunk {
    /// The old text this hunk replaces (empty for an insertion: the place it goes).
    pub a_range: Range<usize>,
    /// The new text (empty for a deletion: the place it was).
    pub b_range: Range<usize>,
    pub kind: Kind,
    pub class: Class,
    /// The new text itself, `&b[b_range]`, so that [`apply`] needs only the old text.
    pub new: String,
    /// Inside a replacement: the characters that differ, sorted (when [`Options::chars`]).
    /// Inside a move whose paragraph was also edited: the words that differ between where it
    /// left (`a_range` of the parts, in the old text) and where it arrived (`b_range`).
    pub parts: Vec<Part>,
    /// For a [`Kind::Move`] hunk, the index of the other half in [`Diff::hunks`].
    pub pair: Option<usize>,
}

impl Hunk {
    /// The old text, `&a[a_range]`.
    pub fn old<'a>(&self, a: &'a str) -> &'a str {
        &a[self.a_range.clone()]
    }
}

/// The result of [`diff`].
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Diff {
    pub hunks: Vec<Hunk>,
    /// Paragraphs of the old and the new text.
    pub a_paragraphs: usize,
    pub b_paragraphs: usize,
    /// Characters (not white space) of the old and the new text.
    pub a_chars: usize,
    pub b_chars: usize,
    /// White-space-only changes left out by [`Options::ignore_space`].
    pub ignored_space: usize,
    /// Number-format-only changes left out by [`Options::ignore_number_format`].
    pub ignored_format: usize,
    /// Characters (not white space) inside the hunks, old side and new side: what a reader
    /// has to look at again.
    pub a_changed_chars: usize,
    pub b_changed_chars: usize,
}

/// Counts of a [`Diff`].
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Stats {
    /// Changes: a move counts once although it has two hunks.
    pub changes: usize,
    pub inserts: usize,
    pub deletes: usize,
    pub replaces: usize,
    pub moves: usize,
    /// Changes per class, in the order of [`Class::ALL`].
    pub by_class: [usize; 9],
    pub a_paragraphs: usize,
    pub b_paragraphs: usize,
    pub a_chars: usize,
    pub b_chars: usize,
    pub a_changed_chars: usize,
    pub b_changed_chars: usize,
    pub ignored_space: usize,
    pub ignored_format: usize,
}

impl Stats {
    pub fn count(&self, c: Class) -> usize {
        self.by_class[c as usize]
    }
}

impl Diff {
    /// True when nothing (that was not ignored) changed.
    pub fn is_empty(&self) -> bool {
        self.hunks.is_empty()
    }

    pub fn stats(&self) -> Stats {
        let mut s = Stats {
            a_paragraphs: self.a_paragraphs,
            b_paragraphs: self.b_paragraphs,
            a_chars: self.a_chars,
            b_chars: self.b_chars,
            a_changed_chars: self.a_changed_chars,
            b_changed_chars: self.b_changed_chars,
            ignored_space: self.ignored_space,
            ignored_format: self.ignored_format,
            ..Stats::default()
        };
        for h in &self.hunks {
            match h.kind {
                Kind::Insert => s.inserts += 1,
                Kind::Delete => s.deletes += 1,
                Kind::Replace => s.replaces += 1,
                // Count a move at its arrival half.
                Kind::Move if h.a_range.is_empty() => s.moves += 1,
                Kind::Move => continue,
            }
            s.changes += 1;
            s.by_class[h.class as usize] += 1;
        }
        s
    }
}

/// Compares `a` (old) with `b` (new).
pub fn diff(a: &str, b: &str, opts: &Options) -> Diff {
    engine::diff(a, b, opts)
}

/// Rebuilds the new text from the old one and a diff: every hunk's `a_range` replaced by its
/// `new` text. Equal to `b` for a diff made with [`Options::EXACT`]; otherwise equal to `b`
/// except for the spacing and number-format changes that were left out.
pub fn apply(a: &str, d: &Diff) -> String {
    let mut out = String::with_capacity(a.len() + 64);
    let mut cur = 0;
    for h in &d.hunks {
        out.push_str(&a[cur..h.a_range.start]);
        out.push_str(&h.new);
        cur = h.a_range.end;
    }
    out.push_str(&a[cur..]);
    out
}
