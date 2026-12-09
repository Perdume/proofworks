//! Lengths in every unit at once, and cutting text to a limit.

use crate::Options;
use crate::column::{Column, ORACLE_MAX_BYTES, unit_len};
use crate::grapheme::{for_each_boundary, grapheme_count};
use crate::legacy::{self, Legacy};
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
    /// X (Twitter) weighted length ([`x`](crate::x)): the limit is 280.
    X,
    /// SMS segments ([`sms`](crate::sms)): how many messages the text is sent as.
    Sms,
    /// CP949 bytes ([`legacy`](crate::legacy)); no value if a character is not
    /// in CP949.
    Cp949,
    /// Strict EUC-KR (KS X 1001) bytes; no value if a character is not in it.
    EucKr,
    /// The unit of a database column's declared length
    /// ([`column`](crate::column)); no value if the column cannot store a
    /// character of the text.
    Column(Column),
}

impl Unit {
    /// Every unit, in the order of [`Measure`]'s fields.
    pub const ALL: [Unit; 5] = [Unit::Utf8, Unit::Utf16, Unit::CodePoints, Unit::Graphemes, Unit::Width];

    /// The platform units: X, SMS, CP949, EUC-KR and every database column.
    pub const PLATFORMS: [Unit; 12] = [
        Unit::X,
        Unit::Sms,
        Unit::Cp949,
        Unit::EucKr,
        Unit::Column(Column::MysqlUtf8mb4),
        Unit::Column(Column::MysqlUtf8mb3),
        Unit::Column(Column::Postgres),
        Unit::Column(Column::SqlServerNvarchar),
        Unit::Column(Column::SqlServerVarcharUtf8),
        Unit::Column(Column::OracleByte),
        Unit::Column(Column::OracleChar),
        Unit::Column(Column::OracleNvarchar2),
    ];

    /// The unit's name on the command line and in JSON.
    pub fn name(self) -> &'static str {
        match self {
            Unit::Utf8 => "utf8",
            Unit::Utf16 => "utf16",
            Unit::CodePoints => "code_points",
            Unit::Graphemes => "graphemes",
            Unit::Width => "width",
            Unit::X => "x",
            Unit::Sms => "sms",
            Unit::Cp949 => "cp949",
            Unit::EucKr => "euc_kr",
            Unit::Column(c) => c.name(),
        }
    }

    /// Parses a unit name ([`Unit::name`], plus `bytes`, `js`, `chars`, `python`,
    /// `cells`, `twitter`, `euckr` and the [`Column::from_name`] aliases).
    pub fn from_name(s: &str) -> Option<Unit> {
        Some(match s {
            "utf8" | "utf-8" | "bytes" => Unit::Utf8,
            "utf16" | "utf-16" | "js" => Unit::Utf16,
            "code_points" | "code-points" | "codepoints" | "chars" | "python" => Unit::CodePoints,
            "graphemes" | "grapheme" | "clusters" => Unit::Graphemes,
            "width" | "cells" | "columns" => Unit::Width,
            "x" | "twitter" => Unit::X,
            "sms" => Unit::Sms,
            "cp949" | "uhc" | "ms949" => Unit::Cp949,
            "euc_kr" | "euc-kr" | "euckr" | "ksx1001" => Unit::EucKr,
            other => Unit::Column(Column::from_name(&other.replace('-', "_"))?),
        })
    }

    /// The limit a unit has by itself: 280 for X, 1 message for SMS.
    pub fn default_limit(self) -> Option<usize> {
        match self {
            Unit::X => Some(280),
            Unit::Sms => Some(1),
            _ => None,
        }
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
    /// The length in `unit`, for the units in [`Unit::ALL`] (`None` for the
    /// platform units, which [`length`] computes).
    pub fn get(&self, unit: Unit) -> Option<usize> {
        Some(match unit {
            Unit::Utf8 => self.utf8,
            Unit::Utf16 => self.utf16,
            Unit::CodePoints => self.code_points,
            Unit::Graphemes => self.graphemes,
            Unit::Width => return self.width,
            _ => return None,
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

/// Length of `s` in `unit`. `None` for [`Unit::Width`] with controls, for CP949
/// and EUC-KR with a character they do not have, for a column that cannot
/// store a character, and for X when its expressions run out of steps.
///
/// [`Unit::X`] compiles twitter-text's expressions once per process with the
/// `std` feature and on every call without it; there, build one
/// [`x::Counter`](crate::x::Counter) and reuse it.
pub fn length(s: &str, unit: Unit, opts: &Options) -> Option<usize> {
    Some(match unit {
        Unit::Utf8 => s.len(),
        Unit::Utf16 => s.encode_utf16().count(),
        Unit::CodePoints => s.chars().count(),
        Unit::Graphemes => grapheme_count(s),
        Unit::Width => return crate::width(s, opts),
        Unit::X => return crate::x::with_default(|x| x.weighted_length(s)).ok().map(|w| w as usize),
        Unit::Sms => crate::sms::sms(s).segments,
        Unit::Cp949 => return legacy::bytes(s, Legacy::Cp949),
        Unit::EucKr => return legacy::bytes(s, Legacy::EucKr),
        Unit::Column(c) => {
            if column_stop(s, c).is_some() {
                return None;
            }
            crate::column::column_length(s, c)
        }
    })
}

/// The first character a column can never store, by byte offset.
fn column_stop(s: &str, c: Column) -> Option<usize> {
    s.char_indices()
        .find(|&(_, ch)| match c {
            Column::MysqlUtf8mb3 => (ch as u32) > 0xFFFF,
            Column::Postgres => ch == '\0',
            _ => false,
        })
        .map(|(i, _)| i)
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
    /// The cut stopped before the character at this byte offset because the unit
    /// cannot count it: a C0/C1 control for [`Unit::Width`], a character CP949
    /// or EUC-KR does not have, one the column cannot store, U+FFFE, U+FEFF or
    /// U+FFFF for [`Unit::X`].
    pub stopped_at: Option<usize>,
}

impl Fit {
    fn empty() -> Fit {
        Fit { end: 0, length: 0, complete: true, stopped_at_control: false, stopped_at: None }
    }
}

/// The longest prefix of `s` that ends on a grapheme cluster boundary and is at
/// most `limit` long in `unit`. Clusters are added in order until the next one
/// would exceed the limit or holds a character the unit cannot count.
///
/// For [`Unit::Sms`] the limit is a number of messages. For [`Unit::X`] the
/// cut is the longest prefix whose own weighted length fits (a complete URL
/// weighs 23 however long it is) and that does not end inside a URL: a URL is
/// kept whole or left out ([`x::Counter::fit`](crate::x::Counter::fit)
/// explains the search).
///
/// ```
/// use textmeasure::{fit, Options, Unit};
/// let s = "가나다👍🏽라";
/// let f = fit(s, Unit::Utf16, 5, &Options::default());
/// assert_eq!(&s[..f.end], "가나다"); // the emoji is 4 units; never cut in half
/// ```
pub fn fit(s: &str, unit: Unit, limit: usize, opts: &Options) -> Fit {
    match unit {
        Unit::Width => fit_width(s, limit, opts),
        Unit::X => crate::x::with_default(|x| x.fit(s, limit)),
        Unit::Sms => fit_search(s, limit, |p| Some(crate::sms::sms(p).segments)),
        _ => fit_additive(s, unit, limit),
    }
}

/// Clusters whose lengths add up.
fn fit_additive(s: &str, unit: Unit, limit: usize) -> Fit {
    let mut out = Fit::empty();
    let mut start = 0;
    let mut bytes = 0;
    let mut done = false;
    let oracle_char = unit == Unit::Column(Column::OracleChar);
    for_each_boundary(s, |b| {
        if done {
            return;
        }
        let g = &s[start..b];
        let mut n = 0;
        for (i, c) in g.char_indices() {
            let k = match unit {
                Unit::Utf8 => Some(c.len_utf8()),
                Unit::Utf16 => Some(c.len_utf16()),
                Unit::CodePoints => Some(1),
                Unit::Cp949 => legacy::char_bytes(c, Legacy::Cp949),
                Unit::EucKr => legacy::char_bytes(c, Legacy::EucKr),
                Unit::Column(col) => match column_stop(&g[i..i + c.len_utf8()], col) {
                    Some(_) => None,
                    None => Some(unit_len(c, col.unit())),
                },
                _ => Some(0),
            };
            match k {
                Some(k) => n += k,
                None => {
                    out.complete = false;
                    out.stopped_at = Some(start + i);
                    done = true;
                    return;
                }
            }
        }
        if unit == Unit::Graphemes {
            n = 1;
        }
        if out.length + n > limit || (oracle_char && bytes + g.len() > ORACLE_MAX_BYTES) {
            out.complete = false;
            done = true;
            return;
        }
        bytes += g.len();
        out.length += n;
        out.end = b;
        start = b;
    });
    out
}

/// Binary search over cluster boundaries for a length that never shrinks as
/// the text grows (SMS segments).
fn fit_search(s: &str, limit: usize, len: impl Fn(&str) -> Option<usize>) -> Fit {
    let mut out = Fit::empty();
    let whole = len(s).unwrap_or(usize::MAX);
    if whole <= limit {
        out.end = s.len();
        out.length = whole;
        return out;
    }
    out.complete = false;
    let bounds = crate::grapheme_boundaries(s);
    let (mut lo, mut hi) = (0, bounds.len() - 1); // lo fits (or is 0), hi does not
    while hi - lo > 1 {
        let mid = (lo + hi) / 2;
        match len(&s[..bounds[mid]]) {
            Some(v) if v <= limit => lo = mid,
            _ => hi = mid,
        }
    }
    let v = len(&s[..bounds[lo]]).unwrap_or(0);
    if v <= limit {
        out.end = bounds[lo];
        out.length = v;
    }
    out
}

fn fit_width(s: &str, limit: usize, opts: &Options) -> Fit {
    let mut out = Fit::empty();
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
                out.stopped_at = Some(i);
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
