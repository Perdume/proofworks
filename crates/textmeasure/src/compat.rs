//! Bug-for-bug Python `wcwidth` 0.8.3.
//!
//! [`wcswidth`] returns exactly what `wcwidth.wcswidth(s, ambiguous_width=1|2)`
//! returns, including the two behaviours [`width`](crate::width) corrects (a ZWJ
//! swallows any following character; repeated VS15 keeps subtracting, so the
//! result can be 0, -1 or lower for text without control characters). Use it to
//! predict what a Python program using that library will compute; use
//! [`width`](crate::width) to predict the terminal.

use crate::Options;
use crate::width::run;

/// Python `wcwidth.wcswidth(s)` 0.8.3: -1 if `s` contains a C0/C1 control
/// character (unless a ZWJ swallowed it), otherwise the cell count, which can
/// itself be negative after repeated VS15.
///
/// ```
/// use textmeasure::{compat, width, Options};
/// let o = Options::default();
/// assert_eq!(compat::wcswidth("a\u{200D}b", &o), 1); // wcwidth 0.8.3 drops the b
/// assert_eq!(width("a\u{200D}b", &o), Some(2));
/// assert_eq!(compat::wcswidth("⌚\u{FE0E}\u{FE0E}\u{FE0E}", &o), -1);
/// ```
pub fn wcswidth(s: &str, opts: &Options) -> i64 {
    run(s, opts, true, false).unwrap_or(-1)
}

/// Python `wcwidth.wcswidth(s.translate(controls_removed))` 0.8.3: [`wcswidth`]
/// after deleting U+0000..U+001F and U+007F..U+009F, which is what
/// `wcwidth.width(s, control_codes='ignore')` computes for text without escape
/// sequences.
pub fn wcswidth_ignoring_controls(s: &str, opts: &Options) -> i64 {
    run(s, opts, true, true).unwrap_or(-1)
}
