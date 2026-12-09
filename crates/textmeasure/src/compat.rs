//! Python `wcwidth` 0.8.3, result for result.
//!
//! [`wcswidth`] returns exactly what `wcwidth.wcswidth(s, ambiguous_width=1|2)`
//! returns, including on the strings where [`width`](crate::width) differs (a ZWJ
//! outside an emoji sequence, a repeated VS15). Use it to predict what a Python
//! program using that library computes; use [`width`](crate::width) for the
//! terminal.

use crate::Options;
use crate::width::run;

/// Python `wcwidth.wcswidth(s)` 0.8.3: what that function returns for `s`
/// (-1 for text it treats as containing a C0/C1 control character).
///
/// ```
/// use textmeasure::{compat, width, Options};
/// let o = Options::default();
/// assert_eq!(compat::wcswidth("한글 text", &o), 9);
/// assert_eq!(compat::wcswidth("tab\there", &o), -1);
/// assert_eq!(width("tab\there", &o), None);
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
