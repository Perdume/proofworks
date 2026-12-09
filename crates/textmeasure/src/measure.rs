//! Lengths in every unit at once, and cutting text to a limit.

use crate::Options;
use crate::grapheme::{for_each_boundary, grapheme_count};
use crate::width::{WidthMachine, is_c0_c1};

/// Controls that have no width (every C0/C1 control except NUL, which is zero).
fn unmeasurable(c: char) -> bool {
    c != '\0' && is_c0_c1(c)
}

/// A unit text length is counted in.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
#[non_exhaustive]
pub enum Unit {
    /// UTF-8 bytes: Rust `str::len`, Go `len`, Python `len(s.encode())`, MySQL
    /// `LENGTH`, HTTP `Content-Length`.
    Utf8,
    /// UTF-16 code units: JavaScript `.length`, HTML `maxlength`/`minlength`,
    /// Java/C# `String.length`, SQL Server `nvarchar(n)`.
    Utf16,
    /// Unicode code points (scalar values): Python `len`, Rust `chars().count()`,
    /// PostgreSQL `char_length`, MySQL `CHAR_LENGTH`.
    CodePoints,
    /// Extended grapheme clusters (UAX #29): what a reader counts as characters,
    /// Swift `String.count`, `Intl.Segmenter`.
    Graphemes,
    /// Terminal cells ([`width`](crate::width)). Unmeasurable (C0/C1 controls)
    /// text has no value in this unit.
    Width,
}

impl Unit {
    /// Every unit, in the order of [`Measure`]'s fields.
    pub const ALL: [Unit; 5] = [Unit::Utf8, Unit::Utf16, Unit::CodePoints, Unit::Graphemes, Unit::Width];

    /// The unit's name on the command line and in JSON.
    pub fn name(self) -> &'static str {
        match self {
            Unit::Utf8 => "utf8",
            Unit::Utf16 => "utf16",
            Unit::CodePoints => "code_points",
            Unit::Graphemes => "graphemes",
            Unit::Width => "width",
        }
    }

    /// Parses a unit name ([`Unit::name`], plus `bytes`, `js`, `chars`, `python`,
    /// `cells` as aliases).
    pub fn from_name(s: &str) -> Option<Unit> {
        Some(match s {
            "utf8" | "utf-8" | "bytes" => Unit::Utf8,
            "utf16" | "utf-16" | "js" => Unit::Utf16,
            "code_points" | "code-points" | "codepoints" | "chars" | "python" => Unit::CodePoints,
            "graphemes" | "grapheme" | "clusters" => Unit::Graphemes,
            "width" | "cells" | "columns" => Unit::Width,
            _ => return None,
        })
    }
}

/// The length of one string in every unit.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct Measure {
    /// UTF-8 bytes.
    pub utf8: usize,
    /// UTF-16 code units (JavaScript `.length`, HTML `maxlength`).
    pub utf16: usize,
    /// Code points (Python `len`).
    pub code_points: usize,
    /// Extended grapheme clusters.
    pub graphemes: usize,
    /// Terminal cells, `None` if the text has C0/C1 control characters.
    pub width: Option<usize>,
    /// Terminal cells with C0/C1 control characters removed.
    pub width_ignoring_controls: usize,
    /// Line breaks: LF, CR and CRLF each count once. Browsers submit each as
    /// CRLF, so a form field's submitted UTF-16 length is `utf16 + line_breaks`
    /// minus the CRLFs already there.
    pub line_breaks: usize,
}

impl Measure {
    /// The length in `unit`.
    pub fn get(&self, unit: Unit) -> Option<usize> {
        Some(match unit {
            Unit::Utf8 => self.utf8,
            Unit::Utf16 => self.utf16,
            Unit::CodePoints => self.code_points,
            Unit::Graphemes => self.graphemes,
            Unit::Width => return self.width,
        })
    }
}

/// Every length of `s` in one call.
///
/// ```
/// use textmeasure::{measure, Options};
/// let m = measure("한글👍🏽", &Options::default());
/// assert_eq!((m.utf8, m.utf16, m.code_points, m.graphemes, m.width), (14, 6, 4, 3, Some(6)));
/// ```
pub fn measure(s: &str, opts: &Options) -> Measure {
    let mut utf16 = 0;
    let mut code_points = 0;
    let mut line_breaks = 0;
    let mut prev_cr = false;
    for c in s.chars() {
        utf16 += c.len_utf16();
        code_points += 1;
        match c {
            '\n' if prev_cr => {}
            '\n' | '\r' => line_breaks += 1,
            _ => {}
        }
        prev_cr = c == '\r';
    }
    Measure {
        utf8: s.len(),
        utf16,
        code_points,
        graphemes: grapheme_count(s),
        width: crate::width(s, opts),
        width_ignoring_controls: crate::width_ignoring_controls(s, opts),
        line_breaks,
    }
}

/// Length of `s` in `unit` (`None` only for [`Unit::Width`] with controls).
pub fn length(s: &str, unit: Unit, opts: &Options) -> Option<usize> {
    Some(match unit {
        Unit::Utf8 => s.len(),
        Unit::Utf16 => s.encode_utf16().count(),
        Unit::CodePoints => s.chars().count(),
        Unit::Graphemes => grapheme_count(s),
        Unit::Width => return crate::width(s, opts),
    })
}

/// Where [`fit`] cut.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Fit {
    /// Byte length of the longest prefix that fits: `&s[..end]`. Always a grapheme
    /// cluster boundary, so no accent, emoji part or Hangul jamo is split off.
    pub end: usize,
    /// Length of `&s[..end]` in the unit.
    pub length: usize,
    /// The whole string fits.
    pub complete: bool,
    /// [`Unit::Width`] only: the cut stopped before a C0/C1 control character,
    /// which has no width.
    pub stopped_at_control: bool,
}

/// The longest prefix of `s` that ends on a grapheme cluster boundary and is at
/// most `limit` long in `unit`. Clusters are added in order until the next one
/// would exceed the limit.
///
/// ```
/// use textmeasure::{fit, Options, Unit};
/// let s = "가나다👍🏽라";
/// let f = fit(s, Unit::Utf16, 5, &Options::default());
/// assert_eq!(&s[..f.end], "가나다"); // the emoji is 4 units; never cut in half
/// ```
pub fn fit(s: &str, unit: Unit, limit: usize, opts: &Options) -> Fit {
    if unit == Unit::Width {
        return fit_width(s, limit, opts);
    }
    let mut out = Fit { end: 0, length: 0, complete: true, stopped_at_control: false };
    let mut start = 0;
    let mut done = false;
    for_each_boundary(s, |b| {
        if done {
            return;
        }
        let g = &s[start..b];
        let n = match unit {
            Unit::Utf8 => g.len(),
            Unit::Utf16 => g.chars().map(char::len_utf16).sum(),
            Unit::CodePoints => g.chars().count(),
            _ => 1,
        };
        if out.length + n > limit {
            out.complete = false;
            done = true;
            return;
        }
        out.length += n;
        out.end = b;
        start = b;
    });
    out
}

fn fit_width(s: &str, limit: usize, opts: &Options) -> Fit {
    let mut out = Fit { end: 0, length: 0, complete: true, stopped_at_control: false };
    let mut m = WidthMachine::new(opts, false);
    let mut chars = s.char_indices().peekable();
    let mut done = false;
    for_each_boundary(s, |b| {
        if done {
            return;
        }
        // Feed the cluster ending at b; abandon it if it holds a control.
        let mut trial = m.clone();
        while let Some(&(i, c)) = chars.peek() {
            if i >= b {
                break;
            }
            chars.next();
            if unmeasurable(c) {
                out.complete = false;
                out.stopped_at_control = true;
                done = true;
                return;
            }
            trial.feed(c, chars.peek().map(|&(_, n)| n));
        }
        let w = trial.value().unwrap_or(0).max(0) as usize;
        if w > limit {
            out.complete = false;
            done = true;
            return;
        }
        m = trial;
        out.length = w;
        out.end = b;
    });
    out
}
