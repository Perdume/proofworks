//! Extended grapheme clusters, UAX #29 (Unicode 17.0) rules GB1-GB999.

use crate::props::{Gcb, InCb, Props, props};

/// Rule state carried from one code point to the next.
#[derive(Clone, Copy, Debug)]
pub(crate) struct GbState {
    prev: Gcb,
    /// GB9c: 0 none, 1 after InCB=Consonant [Extend|Linker]* (no Linker yet), 2 with a Linker.
    incb: u8,
    /// GB11: 0 none, 1 after ExtPict Extend*, 2 after ExtPict Extend* ZWJ.
    emoji: u8,
    /// GB12/GB13: odd number of regional indicators immediately before.
    ri_odd: bool,
}

impl GbState {
    pub(crate) fn start(p: Props) -> GbState {
        let mut s = GbState { prev: Gcb::Other, incb: 0, emoji: 0, ri_odd: false };
        s.advance(p);
        s
    }

    /// Is there a grapheme cluster boundary before a code point with properties `p`?
    pub(crate) fn breaks_before(&self, p: Props) -> bool {
        use Gcb::*;
        let cur = p.gcb();
        match (self.prev, cur) {
            (Cr, Lf) => return false,              // GB3
            (Control | Cr | Lf, _) => return true, // GB4
            (_, Control | Cr | Lf) => return true, // GB5
            (L, L | V | Lv | Lvt) => return false, // GB6
            (Lv | V, V | T) => return false,       // GB7
            (Lvt | T, T) => return false,          // GB8
            (_, Extend | Zwj) => return false,     // GB9
            (_, SpacingMark) => return false,      // GB9a
            (Prepend, _) => return false,          // GB9b
            _ => {}
        }
        if self.incb == 2 && p.incb() == InCb::Consonant {
            return false; // GB9c
        }
        if self.prev == Zwj && self.emoji == 2 && p.ext_pict() {
            return false; // GB11
        }
        if self.prev == RegionalIndicator && cur == RegionalIndicator && self.ri_odd {
            return false; // GB12, GB13
        }
        true // GB999
    }

    /// Move past a code point with properties `p`.
    pub(crate) fn advance(&mut self, p: Props) {
        let cur = p.gcb();
        self.incb = match p.incb() {
            InCb::Consonant => 1,
            InCb::Linker if self.incb != 0 => 2,
            InCb::Extend if self.incb != 0 => self.incb,
            _ => 0,
        };
        self.emoji = if p.ext_pict() {
            1
        } else {
            match (cur, self.emoji) {
                (Gcb::Extend, 1) => 1,
                (Gcb::Zwj, 1) => 2,
                _ => 0,
            }
        };
        self.ri_odd = cur == Gcb::RegionalIndicator && !(self.prev == Gcb::RegionalIndicator && self.ri_odd);
        self.prev = cur;
    }
}

/// Iterator over the extended grapheme clusters of a string (see [`graphemes`]).
#[derive(Clone, Debug)]
pub struct Graphemes<'a> {
    s: &'a str,
    pos: usize,
}

/// The extended grapheme clusters of `s` (UAX #29, Unicode 17.0): what a reader
/// sees as one character, what `Intl.Segmenter` yields, what a cursor steps over.
///
/// ```
/// let g: Vec<&str> = textmeasure::graphemes("e\u{301}👍🏽🇰🇷").collect();
/// assert_eq!(g, ["e\u{301}", "👍🏽", "🇰🇷"]);
/// ```
pub fn graphemes(s: &str) -> Graphemes<'_> {
    Graphemes { s, pos: 0 }
}

impl<'a> Graphemes<'a> {
    /// The rest of the string, not yet returned.
    pub fn as_str(&self) -> &'a str {
        &self.s[self.pos..]
    }
}

impl<'a> Iterator for Graphemes<'a> {
    type Item = &'a str;

    fn next(&mut self) -> Option<&'a str> {
        let rest = &self.s[self.pos..];
        let mut it = rest.char_indices();
        let (_, first) = it.next()?;
        let mut st = GbState::start(props(first));
        let mut end = rest.len();
        for (i, c) in it {
            let p = props(c);
            if st.breaks_before(p) {
                end = i;
                break;
            }
            st.advance(p);
        }
        self.pos += end;
        Some(&rest[..end])
    }
}

impl core::iter::FusedIterator for Graphemes<'_> {}

/// Number of extended grapheme clusters in `s`.
pub fn grapheme_count(s: &str) -> usize {
    let mut chars = s.chars();
    let Some(first) = chars.next() else { return 0 };
    let mut st = GbState::start(props(first));
    let mut n = 1;
    for c in chars {
        let p = props(c);
        if st.breaks_before(p) {
            n += 1;
        }
        st.advance(p);
    }
    n
}

/// Calls `f` with the byte offset of every grapheme cluster boundary inside `s`
/// and at its end (not at 0). Offsets are increasing.
pub(crate) fn for_each_boundary(s: &str, mut f: impl FnMut(usize)) {
    let mut it = s.char_indices();
    let Some((_, first)) = it.next() else { return };
    let mut st = GbState::start(props(first));
    for (i, c) in it {
        let p = props(c);
        if st.breaks_before(p) {
            f(i);
        }
        st.advance(p);
    }
    f(s.len());
}
