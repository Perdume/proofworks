//! Terminal display width in cells.
//!
//! Per code point this is exactly Python `wcwidth` 0.8.3 `wcwidth()` (every one of
//! the 1,114,112 code points, both `ambiguous_width` settings; tests/data). For
//! strings it is that library's `wcswidth()` state machine (grapheme clusters
//! capped at 2 cells, VS16 widens, VS15 narrows, spacing marks and virama
//! conjuncts, emoji ZWJ sequences, regional indicator pairs, skin tones), with two
//! corrections that the [`compat`](crate::compat) module leaves in:
//!
//! 1. A ZWJ swallows the next character only in an emoji ZWJ sequence (the last
//!    measured character is an emoji or regional indicator and the next one is
//!    Extended_Pictographic). wcwidth 0.8.3 swallows whatever follows any ZWJ, so
//!    `"a\u{200D}b"` measures 1 and `"一\u{200D}一"` measures 2, against its own
//!    specification ("only the ZWJ itself is zero-width").
//! 2. VS15 narrows a wide character once. wcwidth 0.8.3 subtracts a cell for every
//!    repeated VS15, so `"⌚\u{FE0E}\u{FE0E}\u{FE0E}"` measures -1 and four measure -2.

use crate::Options;
use crate::props::{Props, is_fitzpatrick, is_regional_indicator, props, props_u32};

const NONE: u32 = u32::MAX;

/// The wcswidth state machine, fed one code point at a time.
#[derive(Clone, Debug)]
pub(crate) struct WidthMachine {
    ambiguous_wide: bool,
    compat: bool,
    total: i64,
    cluster: i64,
    /// wcwidth's `last_measured_idx >= 0`: a base that VS16/VS15/Mc may modify.
    last_valid: bool,
    /// wcwidth's `last_measured_ucs` (NONE for -1).
    last_ucs: u32,
    last_w: i64,
    prev_virama: bool,
    /// Consecutive regional indicators immediately before the next code point.
    ri_run: u32,
    /// The previous ZWJ consumed this code point.
    skip_next: bool,
    control: bool,
}

#[inline]
fn emoji_zwj_member(cp: u32) -> bool {
    cp != NONE && (is_regional_indicator(cp) || props_u32(cp).ext_pict())
}

impl WidthMachine {
    pub(crate) fn new(opts: &Options, compat: bool) -> WidthMachine {
        WidthMachine {
            ambiguous_wide: opts.ambiguous_wide,
            compat,
            total: 0,
            cluster: 0,
            last_valid: false,
            last_ucs: NONE,
            last_w: 0,
            prev_virama: false,
            ri_run: 0,
            skip_next: false,
            control: false,
        }
    }

    /// Width if the text ended here; None once a C0/C1 control was measured.
    #[inline]
    pub(crate) fn value(&self) -> Option<i64> {
        if self.control { None } else { Some(self.total + self.cluster) }
    }

    /// Feed `c`; `next` is the code point after it in the text, if any.
    pub(crate) fn feed(&mut self, c: char, next: Option<char>) {
        if self.control {
            return;
        }
        let ucs = c as u32;
        let ri = is_regional_indicator(ucs);
        if self.skip_next {
            self.skip_next = false;
            self.ri_run = if ri { self.ri_run + 1 } else { 0 };
            return;
        }
        let p = props(c);
        self.step(ucs, p, next);
        self.ri_run = if ri { self.ri_run + 1 } else { 0 };
    }

    fn step(&mut self, ucs: u32, p: Props, next: Option<char>) {
        // ZWJ
        if ucs == 0x200D {
            if self.prev_virama {
                return;
            }
            let swallow = match next {
                None => false,
                Some(n) => self.compat || (emoji_zwj_member(self.last_ucs) && props(n).ext_pict()),
            };
            if swallow {
                self.last_w = 0;
                self.skip_next = true;
            }
            self.prev_virama = false;
            return;
        }
        // VS16: a narrow base with an emoji-style sequence becomes two cells.
        if ucs == 0xFE0F && self.last_valid {
            if props_u32(self.last_ucs).vs16_widens() {
                self.cluster = 2;
            }
            self.last_valid = false;
            return;
        }
        // VS15: a wide base with a text-style sequence becomes one cell.
        if ucs == 0xFE0E && self.last_valid {
            if props_u32(self.last_ucs).vs15_narrows() && self.last_w == 2 {
                self.total -= 1;
                if !self.compat {
                    self.last_w = 1;
                }
            }
            return;
        }
        if ucs > 0xFFFF {
            if is_regional_indicator(ucs) {
                if self.ri_run % 2 == 1 {
                    self.last_ucs = ucs;
                    return;
                }
            } else if is_fitzpatrick(ucs) && emoji_zwj_member(self.last_ucs) {
                return;
            }
        }
        let w = i64::from(p.wcwidth(self.ambiguous_wide));
        if w < 0 {
            self.control = true;
            return;
        }
        if w > 0 {
            if self.prev_virama {
                self.cluster = 2;
            } else if self.cluster != 0 {
                self.total += self.cluster;
                self.cluster = w;
            } else {
                self.cluster = w;
            }
            self.last_valid = true;
            self.last_ucs = ucs;
            self.last_w = w;
            self.prev_virama = false;
        } else if p.virama() {
            self.prev_virama = true;
        } else if self.last_valid && p.spacing_mark_mc() {
            self.cluster = 2;
            self.last_valid = false;
            self.prev_virama = false;
        } else {
            self.prev_virama = false;
        }
    }
}

/// Runs the machine over `s`, skipping C0/C1 controls when `drop_controls`.
pub(crate) fn run(s: &str, opts: &Options, compat: bool, drop_controls: bool) -> Option<i64> {
    let mut m = WidthMachine::new(opts, compat);
    let keep = |c: &char| !drop_controls || !is_c0_c1(*c);
    let mut it = s.chars().filter(keep).peekable();
    while let Some(c) = it.next() {
        m.feed(c, it.peek().copied());
        if m.control {
            return None;
        }
    }
    m.value()
}

/// C0 and C1 control characters and DEL: U+0000..U+001F, U+007F..U+009F.
#[inline]
pub(crate) fn is_c0_c1(c: char) -> bool {
    let u = c as u32;
    u < 0x20 || (0x7F..0xA0).contains(&u)
}

/// Cells one code point takes in a terminal (Python `wcwidth.wcwidth`): `None` for
/// C0/C1 control characters other than NUL, 0 for NUL, combining marks, format characters and other
/// zero-width code points, 2 for East Asian Wide/Fullwidth (and, with
/// [`Options::ambiguous_wide`], Ambiguous), 1 otherwise.
///
/// ```
/// use textmeasure::{char_width, Options};
/// let o = Options::default();
/// assert_eq!(char_width('a', &o), Some(1));
/// assert_eq!(char_width('한', &o), Some(2));
/// assert_eq!(char_width('\u{301}', &o), Some(0));
/// assert_eq!(char_width('\t', &o), None);
/// assert_eq!(char_width('①', &Options { ambiguous_wide: true }), Some(2));
/// ```
pub fn char_width(c: char, opts: &Options) -> Option<usize> {
    let w = props(c).wcwidth(opts.ambiguous_wide);
    if w < 0 { None } else { Some(w as usize) }
}

/// Cells `s` takes in a terminal, or `None` if it contains a C0/C1 control
/// character (tab, newline, escape, ...), whose effect depends on the cursor.
/// NUL is zero cells, as in wcwidth.
/// See the module notes for the model; [`width_ignoring_controls`] drops controls.
///
/// ```
/// use textmeasure::{width, Options};
/// let o = Options::default();
/// assert_eq!(width("hello", &o), Some(5));
/// assert_eq!(width("안녕", &o), Some(4));
/// assert_eq!(width("👨‍👩‍👧", &o), Some(2));
/// assert_eq!(width("a\nb", &o), None);
/// ```
pub fn width(s: &str, opts: &Options) -> Option<usize> {
    run(s, opts, false, false).map(|w| w.max(0) as usize)
}

/// [`width`] of `s` with every C0/C1 control character removed first (Python
/// `wcwidth.width(s, control_codes='ignore')` for text without escape sequences).
pub fn width_ignoring_controls(s: &str, opts: &Options) -> usize {
    run(s, opts, false, true).map_or(0, |w| w.max(0) as usize)
}
