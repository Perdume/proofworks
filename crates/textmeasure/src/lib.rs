//! # textmeasure
//!
//! How long is this text? The answer depends on who counts, and models guess it
//! wrong. This crate counts exactly, with no dependencies, in `no_std`:
//!
//! | Unit | Who counts this way |
//! |---|---|
//! | UTF-8 bytes | Rust `len`, Go `len`, MySQL `LENGTH`, `Content-Length` |
//! | UTF-16 code units | JavaScript `.length`, HTML `maxlength`, Java, C#, SQL Server `nvarchar` |
//! | code points | Python `len`, PostgreSQL `char_length`, MySQL `CHAR_LENGTH` |
//! | extended grapheme clusters | readers, `Intl.Segmenter`, Swift `String.count` |
//! | terminal cells | `wcwidth`, column alignment in a terminal |
//!
//! Grapheme clusters follow UAX #29 for Unicode 17.0 and agree with every case of
//! the official `GraphemeBreakTest.txt` and with `Intl.Segmenter` of Node 22 (ICU
//! 78). Terminal width per code point is exactly Python `wcwidth` 0.8.3; for strings
//! see [`width`] (and [`compat`] for that library's exact string results). [`scan`] lists
//! invisible, bidi, control and other characters a reader cannot see, and [`fit`]
//! cuts text to a limit without splitting a character.
//!
//! ```
//! use textmeasure::{measure, Options};
//! let m = measure("👨‍👩‍👧 가족", &Options::default());
//! assert_eq!(m.utf8, 25);       // bytes
//! assert_eq!(m.utf16, 11);      // JavaScript "…".length
//! assert_eq!(m.code_points, 8); // Python len("…")
//! assert_eq!(m.graphemes, 4);   // what a reader counts
//! assert_eq!(m.width, Some(7)); // terminal cells
//! ```

#![no_std]
#![forbid(unsafe_code)]
#![warn(missing_docs)]

extern crate alloc;
#[cfg(feature = "std")]
extern crate std;

pub mod column;
pub mod compat;
mod grapheme;
pub mod legacy;
mod measure;
mod props;
mod scan;
pub mod sms;
pub mod x;
#[rustfmt::skip]
mod tables;
mod width;

pub use grapheme::{Graphemes, grapheme_count, graphemes};
pub use measure::{Fit, Measure, Unit, fit, length, measure};
pub use scan::{Finding, Kind, hidden_tag_text, kind_of, name, scan};
pub use tables::UNICODE_VERSION;
pub use width::{char_width, width, width_ignoring_controls};

/// Measurement options.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct Options {
    /// Count East Asian Ambiguous characters (`①`, `★`, `°`, Greek, Cyrillic, box
    /// drawing, ...) as two cells, as CJK terminals and legacy Korean, Chinese
    /// and Japanese fonts do (wcwidth `ambiguous_width=2`). Default one cell.
    pub ambiguous_wide: bool,
}

/// Grapheme cluster boundaries of `s` as byte offsets, including 0 and `s.len()`
/// (empty text has the single boundary 0).
pub fn grapheme_boundaries(s: &str) -> alloc::vec::Vec<usize> {
    let mut v = alloc::vec![0];
    grapheme::for_each_boundary(s, |b| v.push(b));
    v
}
